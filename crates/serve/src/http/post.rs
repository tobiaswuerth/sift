use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body, Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HOST};
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use sift_core::num::wide;
use sift_core::time::spanned;
use tokio::runtime::Runtime;

use crate::http::exchange::{JSON, Post, Posted, Received};

const MOST_ANSWER: usize = 64 << 20;
const CONNECT_REACH: Duration = Duration::from_secs(2);
const LEAST_WAIT: Duration = Duration::from_millis(1);

fn unreachable(address: &str, error: &impl std::fmt::Display) -> Posted {
    Posted::Unreachable(format!("{address} could not be reached: {error}"))
}

fn broken(address: &str, error: &hyper::Error) -> Posted {
    let said = format!("{address} broke off the call: {error}");
    if error.is_closed() || error.is_incomplete_message() || error.is_canceled() {
        Posted::Gone(said)
    } else {
        Posted::Failed(said)
    }
}

fn connected(address: &str, wait: Duration) -> io::Result<tokio::net::TcpStream> {
    let reach = CONNECT_REACH.min(wait).max(LEAST_WAIT);
    let mut last = io::Error::new(io::ErrorKind::NotFound, "the address names no place");
    for place in address.to_socket_addrs()? {
        match TcpStream::connect_timeout(&place, reach) {
            Ok(stream) => {
                stream.set_nonblocking(true)?;
                return tokio::net::TcpStream::from_std(stream);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

fn opened(address: &str, wait: Duration) -> io::Result<Connected> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build()?;
    let stream = {
        let _entered = runtime.enter();
        connected(address, wait)?
    };
    Ok(Connected { runtime, stream })
}

struct Connected {
    runtime: Runtime,
    stream: tokio::net::TcpStream,
}

async fn sent(asked: Request<Full<Bytes>>, stream: tokio::net::TcpStream) -> hyper::Result<Response<Incoming>> {
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    sender.send_request(asked).await
}

async fn exchanged(request: &Post<'_>, stream: tokio::net::TcpStream) -> Result<Received, Posted> {
    let address = request.address;
    let asked = Request::builder()
        .method(Method::POST)
        .uri(request.path)
        .header(HOST, address)
        .header(AUTHORIZATION, format!("Bearer {}", request.token))
        .header(CONTENT_TYPE, JSON)
        .body(Full::new(Bytes::copy_from_slice(request.body)))
        .map_err(|error| Posted::Failed(format!("the call to {address} cannot be written: {error}")))?;
    let answered = sent(asked, stream).await.map_err(|error| broken(address, &error))?;
    let status = answered.status().as_u16();
    if answered.body().size_hint().lower() > wide(MOST_ANSWER) {
        let reason = format!("{address} promised more than {} MiB: none of it is read", MOST_ANSWER >> 20);
        return Err(Posted::Failed(reason));
    }
    let collected = Limited::new(answered.into_body(), MOST_ANSWER).collect().await;
    let body = collected.map_err(|error| Posted::Failed(format!("{address} answered past what is read: {error}")))?;
    Ok(Received { status, body: body.to_bytes().to_vec() })
}

pub(crate) fn post(request: &Post<'_>, wait: Duration) -> Result<Received, Posted> {
    let address = request.address;
    let waited = wait.max(LEAST_WAIT);
    let Connected { runtime, stream } = opened(address, waited).map_err(|error| unreachable(address, &error))?;
    runtime.block_on(async {
        match tokio::time::timeout(waited, exchanged(request, stream)).await {
            Ok(received) => received,
            Err(elapsed) => {
                Err(Posted::Failed(format!("{address} did not answer within {} ({elapsed})", spanned(waited))))
            }
        }
    })
}

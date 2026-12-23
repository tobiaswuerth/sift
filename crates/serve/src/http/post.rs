use std::error::Error;
use std::io;
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body, Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HOST, SERVER};
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use sift_core::num::wide;
use sift_core::time::spanned;
use sift_tls::mistrust::{Blemish, Mistrust};
use sift_tls::trust::Trusted;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::runtime::Runtime;

use crate::http::exchange::{Assurance, DOOR_SIGN, JSON, Post, Posted, Received};
use crate::http::secured::{GREETING, joined};

const MOST_ANSWER: usize = 64 << 20;
const CONNECT_REACH: Duration = Duration::from_secs(2);
const LEAST_WAIT: Duration = Duration::from_millis(1);
const NAME_IT: &str = ": name the certificate that vouches for it when adding its collection (`--certificate FILE`), its \
                       authority's or, where it signed itself, its own";
const OWN_CERTIFICATE: &str = ": its operator gives the door a certificate of its own, issued by that authority or \
                               signed by itself without CA:TRUE";
const NEW_CERTIFICATE: &str = ": its operator gives it a new one";
const BY_ITS_NAME: &str = ": call it by a name its certificate holds, or have it given a certificate for this name";
const GIVE_IT_ONE: &str = ": where it is a sift door, its operator gives it a certificate and a key with `sift door`";
const UP_TO_DATE: &str = ": its operator brings it up to date";
const AGAIN: &str = ": try again";

fn unreachable(address: &str, error: &impl std::fmt::Display) -> Posted {
    Posted::Unreachable(format!("{address} could not be reached: {error}"))
}

const fn advised(mistrust: &Mistrust) -> &'static str {
    match mistrust {
        Mistrust::Unvouched(_) | Mistrust::Rootless(_) => NAME_IT,
        Mistrust::Blemished(Blemish::Authority) => OWN_CERTIFICATE,
        Mistrust::Blemished(Blemish::Expired) => NEW_CERTIFICATE,
        Mistrust::Blemished(Blemish::Misnamed) => BY_ITS_NAME,
        Mistrust::Plain => GIVE_IT_ONE,
        Mistrust::Outdated => UP_TO_DATE,
        Mistrust::Closed => AGAIN,
        Mistrust::Unnamed(_) | Mistrust::Unfit { .. } | Mistrust::Broken(_) => "",
    }
}

fn ungreeted(address: &str, mistrust: &Mistrust) -> Posted {
    Posted::Unreachable(format!("{address} was not greeted over TLS: {mistrust}{}", advised(mistrust)))
}

fn broken(address: &str, error: &hyper::Error) -> Posted {
    let said = format!("{address} broke off the call: {error}");
    let cut = error.source().is_some_and(<dyn Error>::is::<io::Error>);
    if cut || error.is_closed() || error.is_incomplete_message() || error.is_canceled() {
        Posted::Gone(said)
    } else {
        Posted::Foreign(said)
    }
}

fn signed(answered: &Response<Incoming>) -> bool {
    answered.headers().get(SERVER).is_some_and(|sign| sign == DOOR_SIGN)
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

async fn sent<Stream>(asked: Request<Full<Bytes>>, stream: Stream) -> hyper::Result<Response<Incoming>>
where
    Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    sender.send_request(asked).await
}

fn trusted(request: &Post<'_>, stream: &tokio::net::TcpStream) -> Result<Option<Trusted>, Posted> {
    match request.trust {
        Assurance::Signed => Ok(None),
        Assurance::Named(trusted) => Ok(Some(trusted.clone())),
        Assurance::Platform { roots, near } => {
            if stream.peer_addr().is_ok_and(|peer| near(&peer.ip())) {
                return Ok(None);
            }
            roots.trusted().map(Some).map_err(|mistrust| ungreeted(request.address, &mistrust))
        }
    }
}

async fn asked_of(
    request: &Post<'_>,
    asked: Request<Full<Bytes>>,
    stream: tokio::net::TcpStream,
) -> Result<Response<Incoming>, Posted> {
    let address = request.address;
    let answered = match trusted(request, &stream)? {
        None => sent(asked, stream).await,
        Some(trusted) => match tokio::time::timeout(GREETING, joined(stream, &trusted, address)).await {
            Ok(secured) => sent(asked, secured.map_err(|mistrust| ungreeted(address, &mistrust))?).await,
            Err(elapsed) => {
                let within = spanned(GREETING);
                let said = format!("{address} did not finish the TLS greeting within {within} ({elapsed})");
                return Err(Posted::Unreachable(said));
            }
        },
    };
    answered.map_err(|error| broken(address, &error))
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
    let answered = asked_of(request, asked, stream).await?;
    if matches!(request.trust, Assurance::Signed) && !signed(&answered) {
        return Err(Posted::Foreign(format!("{address} is answered by a program that is no sift door")));
    }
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

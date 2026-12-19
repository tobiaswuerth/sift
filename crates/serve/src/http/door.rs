use std::convert::Infallible;
use std::io;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body, Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use sift_core::num::wide;
use tokio::runtime::Runtime;
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

use crate::http::exchange::{Answered, Handler, HttpStatus, Inbound, JSON, refused};

const MOST_HEAD: usize = 16 << 10;
const MOST_BODY: usize = 1 << 20;
const MOST_OPEN: u32 = 64;
const ASKING: Duration = Duration::from_secs(5);
const DRAIN: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const LINGER: Duration = Duration::from_secs(1);
const DOOR_THREADS: usize = 2;
const BEARER: &str = "Bearer ";
const BUSY: &str = "too many calls at once: try again";
const POST_ONLY: &str = "every call is a POST of JSON";
const SLOW_BODY: &str = "the body did not arrive in time";
const UNREAD_BODY: &str = "the body could not be read (give at most 1 MiB)";

pub(crate) struct Listening {
    runtime: Option<Runtime>,
    open: Arc<Semaphore>,
    accepting: Vec<JoinHandle<Infallible>>,
}

fn responded(answered: Answered) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(answered.body)));
    *response.status_mut() = answered.status.code();
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(JSON));
    response
}

async fn inbound(request: Request<Incoming>) -> Result<Inbound, Answered> {
    if request.method() != Method::POST {
        return Err(refused(HttpStatus::MethodNotAllowed, POST_ONLY));
    }
    if request.body().size_hint().lower() > wide(MOST_BODY) {
        return Err(refused(HttpStatus::BadRequest, UNREAD_BODY));
    }
    let path = request.uri().path().to_owned();
    let given = request.headers().get(AUTHORIZATION).map(HeaderValue::as_bytes);
    let token = given.and_then(|bytes| bytes.strip_prefix(BEARER.as_bytes())).unwrap_or_default();
    let bearer = String::from_utf8_lossy(token).into_owned();
    let collected = tokio::time::timeout(ASKING, Limited::new(request.into_body(), MOST_BODY).collect()).await;
    let body = match collected {
        Ok(Ok(body)) => body.to_bytes().to_vec(),
        Ok(Err(error)) => return Err(refused(HttpStatus::BadRequest, &format!("{UNREAD_BODY}: {error}"))),
        Err(elapsed) => return Err(refused(HttpStatus::BadRequest, &format!("{SLOW_BODY}: {elapsed}"))),
    };
    Ok(Inbound { path, bearer, body })
}

async fn answer(request: Request<Incoming>, handler: Handler) -> Answered {
    let asked = match inbound(request).await {
        Ok(asked) => asked,
        Err(answered) => return answered,
    };
    match tokio::task::spawn_blocking(move || handler(&asked)).await {
        Ok(answered) => answered,
        Err(error) => refused(HttpStatus::Failed, &format!("the call broke off: {error}")),
    }
}

async fn serve(stream: tokio::net::TcpStream, handler: Handler, open: Arc<Semaphore>) {
    let permit = open.try_acquire_owned();
    let service = service_fn(move |request: Request<Incoming>| {
        let handler = Arc::clone(&handler);
        let full = permit.is_err();
        async move {
            let answered = if full { refused(HttpStatus::Busy, BUSY) } else { answer(request, handler).await };
            Ok::<_, Infallible>(responded(answered))
        }
    });
    let mut builder = http1::Builder::new();
    builder
        .keep_alive(false)
        .half_close(true)
        .max_buf_size(MOST_HEAD)
        .timer(TokioTimer::new())
        .header_read_timeout(ASKING);
    builder.serve_connection(TokioIo::new(stream), service).await.ok();
}

async fn next_stream(listener: &tokio::net::TcpListener) -> tokio::net::TcpStream {
    loop {
        match listener.accept().await {
            Ok((stream, _)) => return stream,
            Err(_) => tokio::time::sleep(ACCEPT_PAUSE).await,
        }
    }
}

impl Listening {
    pub(crate) fn begin() -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(DOOR_THREADS)
            .thread_name("sift-door")
            .enable_io()
            .enable_time()
            .build()?;
        let permits = usize::try_from(MOST_OPEN).unwrap_or(usize::MAX);
        Ok(Self { runtime: Some(runtime), open: Arc::new(Semaphore::new(permits)), accepting: Vec::new() })
    }

    pub(crate) fn serve(&mut self, listener: TcpListener, handler: Handler) -> io::Result<()> {
        let Some(runtime) = &self.runtime else { return Err(io::Error::other("the door has closed")) };
        listener.set_nonblocking(true)?;
        let listener = {
            let _entered = runtime.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        let open = Arc::clone(&self.open);
        self.accepting.push(runtime.spawn(async move {
            loop {
                let stream = next_stream(&listener).await;
                tokio::spawn(serve(stream, Arc::clone(&handler), Arc::clone(&open)));
            }
        }));
        Ok(())
    }

    pub(crate) fn close(&mut self) {
        self.accepting.iter().for_each(JoinHandle::abort);
        let Some(runtime) = self.runtime.take() else { return };
        let open = Arc::clone(&self.open);
        runtime.block_on(async move { tokio::time::timeout(DRAIN, open.acquire_many_owned(MOST_OPEN)).await.ok() });
        runtime.shutdown_timeout(LINGER);
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.close();
    }
}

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
use sift_core::time::Clock;
use tokio::runtime::Runtime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};
use tokio::task::JoinHandle;

use crate::arrivals::{Arrivals, Arriving, Opening};
use crate::http::exchange::{Answered, Handler, HttpStatus, Inbound, JSON, refused, same};

const MOST_HEAD: usize = 16 << 10;
const MOST_BODY: usize = 1 << 20;
const MOST_OPEN: u32 = 64;
const ASKING: Duration = Duration::from_secs(5);
const DRAIN: Duration = Duration::from_secs(5);
pub(crate) const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const LINGER: Duration = Duration::from_secs(1);
const DOOR_THREADS: usize = 2;
const BEARER: &str = "Bearer ";
const BUSY: &str = "too many calls at once: try again";
const POST_ONLY: &str = "every call is a POST of JSON";
const MISSING_TOKEN: &str = "the token is missing or wrong: send Authorization: Bearer TOKEN";
const SLOW_BODY: &str = "the body did not arrive in time";
const UNREAD_BODY: &str = "the body could not be read (give at most 1 MiB)";

pub(crate) struct Listening {
    runtime: Option<Runtime>,
    open: Arc<Semaphore>,
    accepting: Vec<JoinHandle<Infallible>>,
    clock: Arc<dyn Clock>,
    pause: Duration,
}

fn responded(answered: Answered) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(answered.body)));
    *response.status_mut() = answered.status.code();
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(JSON));
    response
}

async fn inbound(request: Request<Incoming>, token: &str) -> Result<Inbound, Answered> {
    if request.method() != Method::POST {
        return Err(refused(HttpStatus::MethodNotAllowed, POST_ONLY));
    }
    let path = request.uri().path().to_owned();
    let given = request.headers().get(AUTHORIZATION).map(HeaderValue::as_bytes);
    let bearer = given.and_then(|bytes| bytes.strip_prefix(BEARER.as_bytes())).unwrap_or_default();
    if !same(&String::from_utf8_lossy(bearer), token) {
        return Err(refused(HttpStatus::Unauthorized, MISSING_TOKEN));
    }
    if request.body().size_hint().lower() > wide(MOST_BODY) {
        return Err(refused(HttpStatus::BadRequest, UNREAD_BODY));
    }
    let collected = tokio::time::timeout(ASKING, Limited::new(request.into_body(), MOST_BODY).collect()).await;
    let body = match collected {
        Ok(Ok(body)) => body.to_bytes().to_vec(),
        Ok(Err(error)) => return Err(refused(HttpStatus::BadRequest, &format!("{UNREAD_BODY}: {error}"))),
        Err(elapsed) => return Err(refused(HttpStatus::BadRequest, &format!("{SLOW_BODY}: {elapsed}"))),
    };
    Ok(Inbound { path, body })
}

async fn answer(request: Request<Incoming>, handler: Handler, token: &str) -> Answered {
    let asked = match inbound(request, token).await {
        Ok(asked) => asked,
        Err(answered) => return answered,
    };
    match tokio::task::spawn_blocking(move || handler(&asked)).await {
        Ok(answered) => answered,
        Err(error) => refused(HttpStatus::Failed, &format!("the call broke off: {error}")),
    }
}

type Admission = Result<OwnedSemaphorePermit, TryAcquireError>;

async fn serve(stream: tokio::net::TcpStream, handler: Handler, permit: Admission, token: Arc<str>) {
    let service = service_fn(move |request: Request<Incoming>| {
        let handler = Arc::clone(&handler);
        let full = permit.is_err();
        let token = Arc::clone(&token);
        async move {
            let answered =
                if full { refused(HttpStatus::Busy, BUSY) } else { answer(request, handler, token.as_ref()).await };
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

struct Tcp(tokio::net::TcpListener);

pub(crate) fn tcp_opening(listener: TcpListener) -> Opening {
    Box::new(move || {
        listener.set_nonblocking(true)?;
        let registered: Box<dyn Arrivals> = Box::new(Tcp(tokio::net::TcpListener::from_std(listener)?));
        Ok(registered)
    })
}

impl Arrivals for Tcp {
    fn arrive(&self) -> Arriving<'_> {
        Box::pin(async move { self.0.accept().await.and_then(|(stream, _)| stream.into_std()) })
    }
}

async fn arrived(arrivals: &dyn Arrivals) -> io::Result<tokio::net::TcpStream> {
    let stream = arrivals.arrive().await?;
    stream.set_nonblocking(true)?;
    tokio::net::TcpStream::from_std(stream)
}

async fn next_stream(arrivals: &dyn Arrivals, clock: &dyn Clock, pause: Duration) -> tokio::net::TcpStream {
    loop {
        match arrived(arrivals).await {
            Ok(stream) => return stream,
            Err(_) => clock.rest(pause),
        }
    }
}

impl Listening {
    pub(crate) fn begin(clock: Arc<dyn Clock>, pause: Duration) -> io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(DOOR_THREADS)
            .thread_name("sift-door")
            .enable_io()
            .enable_time()
            .build()?;
        let permits = usize::try_from(MOST_OPEN).unwrap_or(usize::MAX);
        Ok(Self {
            runtime: Some(runtime),
            open: Arc::new(Semaphore::new(permits)),
            accepting: Vec::new(),
            clock,
            pause,
        })
    }

    pub(crate) fn serve(&mut self, opening: Opening, handler: Handler, token: String) -> io::Result<()> {
        let Some(runtime) = &self.runtime else { return Err(io::Error::other("the door has closed")) };
        let arrivals = {
            let _entered = runtime.enter();
            opening()?
        };
        let open = Arc::clone(&self.open);
        let clock = Arc::clone(&self.clock);
        let pause = self.pause;
        let token: Arc<str> = token.into();
        self.accepting.push(runtime.spawn(async move {
            loop {
                let stream = next_stream(arrivals.as_ref(), clock.as_ref(), pause).await;
                let admission = Arc::clone(&open).try_acquire_owned();
                tokio::spawn(serve(stream, Arc::clone(&handler), admission, Arc::clone(&token)));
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

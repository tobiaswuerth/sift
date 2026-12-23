use std::convert::Infallible;
use std::io;
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body, Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue, SERVER};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use sift_core::num::wide;
use sift_core::time::Clock;
use sift_tls::identity::Presented;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::runtime::Runtime;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, TryAcquireError};
use tokio::task::JoinHandle;

use crate::arrivals::{Arrivals, Arriving, Opening};
use crate::http::exchange::{Answered, DOOR_SIGN, Handler, HttpStatus, Inbound, JSON, Verifier, refused};
use crate::http::secured::{Welcomed, welcomed};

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
const SLOW_BODY: &str = "the body did not arrive in time";
const UNREAD_BODY: &str = "the body could not be read (give at most 1 MiB)";
const TLS_ONLY: &str = "this door speaks TLS only: call it over https, and trust the certificate it shows";

pub(crate) struct Listening {
    runtime: Option<Runtime>,
    open: Arc<Semaphore>,
    entrances: Vec<Entrance>,
    accepting: Vec<JoinHandle<Infallible>>,
    clock: Arc<dyn Clock>,
    pause: Duration,
}

#[derive(Clone)]
pub(crate) struct Reception {
    pub(crate) handler: Handler,
    pub(crate) guard: Verifier,
    pub(crate) presented: Option<Presented>,
}

struct Entrance {
    arrivals: Arc<dyn Arrivals>,
    reception: Reception,
}

#[derive(Clone, Copy)]
enum Admittance {
    Open,
    Full,
    Plain,
}

fn responded(answered: Answered) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(answered.body)));
    *response.status_mut() = answered.status.code();
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(JSON));
    response.headers_mut().insert(SERVER, HeaderValue::from_static(DOOR_SIGN));
    response
}

async fn inbound(request: Request<Incoming>, guard: &Verifier) -> Result<Inbound, Answered> {
    if request.method() != Method::POST {
        return Err(refused(HttpStatus::MethodNotAllowed, POST_ONLY));
    }
    let path = request.uri().path().to_owned();
    let given = request.headers().get(AUTHORIZATION).map(HeaderValue::as_bytes);
    let bearer = given.and_then(|bytes| bytes.strip_prefix(BEARER.as_bytes())).unwrap_or_default();
    let reach = guard(&String::from_utf8_lossy(bearer))?;
    if request.body().size_hint().lower() > wide(MOST_BODY) {
        return Err(refused(HttpStatus::BadRequest, UNREAD_BODY));
    }
    let collected = tokio::time::timeout(ASKING, Limited::new(request.into_body(), MOST_BODY).collect()).await;
    let body = match collected {
        Ok(Ok(body)) => body.to_bytes().to_vec(),
        Ok(Err(error)) => return Err(refused(HttpStatus::BadRequest, &format!("{UNREAD_BODY}: {error}"))),
        Err(elapsed) => return Err(refused(HttpStatus::BadRequest, &format!("{SLOW_BODY}: {elapsed}"))),
    };
    Ok(Inbound { path, body, reach })
}

async fn answer(request: Request<Incoming>, handler: Handler, guard: &Verifier) -> Answered {
    let asked = match inbound(request, guard).await {
        Ok(asked) => asked,
        Err(answered) => return answered,
    };
    match tokio::task::spawn_blocking(move || handler(&asked)).await {
        Ok(answered) => answered,
        Err(error) => refused(HttpStatus::Failed, &format!("the call broke off: {error}")),
    }
}

type Admission = Result<OwnedSemaphorePermit, TryAcquireError>;

async fn converse<Stream>(stream: Stream, reception: Reception, admittance: Admittance) -> io::Result<()>
where
    Stream: AsyncRead + AsyncWrite + Unpin,
{
    let service = service_fn(move |request: Request<Incoming>| {
        let (handler, guard) = (Arc::clone(&reception.handler), Arc::clone(&reception.guard));
        async move {
            let answered = match admittance {
                Admittance::Open => answer(request, handler, &guard).await,
                Admittance::Full => refused(HttpStatus::Unavailable, BUSY),
                Admittance::Plain => refused(HttpStatus::BadRequest, TLS_ONLY),
            };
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
    builder.serve_connection(TokioIo::new(stream), service).await.map_err(io::Error::other)
}

async fn admit(stream: tokio::net::TcpStream, reception: Reception, admittance: Admittance) -> io::Result<()> {
    let Some(presented) = reception.presented.clone() else {
        return converse(stream, reception, admittance).await;
    };
    match welcomed(stream, &presented).await? {
        Welcomed::Secured(secured) => converse(*secured, reception, admittance).await,
        Welcomed::Plain(stream) => converse(stream, reception, Admittance::Plain).await,
        Welcomed::Gone => Ok(()),
    }
}

async fn serve(stream: tokio::net::TcpStream, reception: Reception, permit: Admission) {
    let admittance = if permit.is_ok() { Admittance::Open } else { Admittance::Full };
    admit(stream, reception, admittance).await.ok();
    drop(permit);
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
            entrances: Vec::new(),
            accepting: Vec::new(),
            clock,
            pause,
        })
    }

    pub(crate) fn serve(&mut self, opening: Opening, reception: Reception) -> io::Result<()> {
        let Some(runtime) = &self.runtime else { return Err(io::Error::other("the door has closed")) };
        let arrivals: Arc<dyn Arrivals> = {
            let _entered = runtime.enter();
            Arc::from(opening()?)
        };
        let entrance = Entrance { arrivals, reception };
        self.accepting.push(self.accept(runtime, &entrance));
        self.entrances.push(entrance);
        Ok(())
    }

    fn accept(&self, runtime: &Runtime, entrance: &Entrance) -> JoinHandle<Infallible> {
        let (arrivals, reception) = (Arc::clone(&entrance.arrivals), entrance.reception.clone());
        let (open, clock, pause) = (Arc::clone(&self.open), Arc::clone(&self.clock), self.pause);
        runtime.spawn(async move {
            loop {
                let stream = next_stream(arrivals.as_ref(), clock.as_ref(), pause).await;
                let admission = Arc::clone(&open).try_acquire_owned();
                tokio::spawn(serve(stream, reception.clone(), admission));
            }
        })
    }

    fn stop(&mut self) -> io::Result<()> {
        let accepting = std::mem::take(&mut self.accepting);
        accepting.iter().for_each(JoinHandle::abort);
        let Some(runtime) = &self.runtime else { return Ok(()) };
        runtime.block_on(async move {
            for running in accepting {
                let broken = running.await.err().filter(|ended| !ended.is_cancelled());
                broken.map_or(Ok(()), |ended| Err(io::Error::other(ended)))?;
            }
            Ok(())
        })
    }

    fn drain(&self) {
        let Some(runtime) = &self.runtime else { return };
        let open = Arc::clone(&self.open);
        runtime.block_on(async move { tokio::time::timeout(DRAIN, open.acquire_many_owned(MOST_OPEN)).await.ok() });
    }

    pub(crate) fn pause(&mut self) -> io::Result<()> {
        self.stop()?;
        self.drain();
        Ok(())
    }

    pub(crate) fn resume(&mut self) {
        let Some(runtime) = &self.runtime else { return };
        self.accepting = self.entrances.iter().map(|entrance| self.accept(runtime, entrance)).collect();
    }

    pub(crate) fn close(&mut self) -> io::Result<()> {
        let stopped = self.stop();
        self.entrances.clear();
        self.drain();
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(LINGER);
        }
        stopped
    }
}

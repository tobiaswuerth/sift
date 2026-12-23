use std::convert::Infallible;
use std::future::poll_fn;
use std::io;
use std::pin::pin;
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body, Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue, SERVER};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use sift_core::num::wide;
use sift_engine::access::Granted;
use sift_tls::identity::Presented;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};

use crate::http::exchange::{Answered, DOOR_SIGN, Handler, HttpStatus, Inbound, JSON, MOST_BODY, Verifier, refused};
use crate::http::secured::{GREETING, Welcomed, welcomed};
use crate::http::taking::Taking;

const MOST_HEAD: usize = 16 << 10;
const ASKING: Duration = Duration::from_secs(5);
const TAKING: Duration = Duration::from_secs(20);
const DRAIN: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const BEARER: &str = "Bearer ";
const BUSY: &str = "too many calls at once: try again";
const POST_ONLY: &str = "every call is a POST of JSON";
const SLOW_BODY: &str = "the body did not arrive in time";
const UNREAD_BODY: &str = "the body could not be read (give at most 1 MiB)";
const STOPPED_CALL: &str =
    "the engine was stopped before it answered this call: make the call again if you still need it";
const TLS_ONLY: &str = "this door speaks TLS only: call it over https, and trust the certificate it shows";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoorWaits {
    pub pause: Duration,
    pub greeting: Duration,
    pub asking: Duration,
    pub taking: Duration,
    pub drain: Duration,
}

impl Default for DoorWaits {
    fn default() -> Self {
        Self { pause: ACCEPT_PAUSE, greeting: GREETING, asking: ASKING, taking: TAKING, drain: DRAIN }
    }
}

#[derive(Clone)]
pub(crate) struct Reception {
    pub(crate) handler: Handler,
    pub(crate) guard: Verifier,
    pub(crate) presented: Option<Presented>,
}

#[derive(Clone, Copy)]
pub(crate) enum Admittance {
    Open,
    Plain,
}

#[derive(Clone)]
pub(crate) struct Connection {
    pub(crate) reception: Reception,
    pub(crate) admittance: Admittance,
    pub(crate) calls: Arc<Semaphore>,
    pub(crate) waits: DoorWaits,
    pub(crate) leaving: watch::Receiver<bool>,
}

fn responded(answered: Answered) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(answered.body)));
    *response.status_mut() = answered.status.code();
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(JSON));
    response.headers_mut().insert(SERVER, HeaderValue::from_static(DOOR_SIGN));
    response
}

fn allowed(request: &Request<Incoming>, guard: &Verifier) -> Result<Granted, Answered> {
    if request.method() != Method::POST {
        return Err(refused(HttpStatus::MethodNotAllowed, POST_ONLY));
    }
    let given = request.headers().get(AUTHORIZATION).map(HeaderValue::as_bytes);
    let bearer = given.and_then(|bytes| bytes.strip_prefix(BEARER.as_bytes())).unwrap_or_default();
    guard(&String::from_utf8_lossy(bearer))
}

async fn inbound(request: Request<Incoming>, reach: Granted, asking: Duration) -> Result<Inbound, Answered> {
    let path = request.uri().path().to_owned();
    if request.body().size_hint().lower() > wide(MOST_BODY) {
        return Err(refused(HttpStatus::BadRequest, UNREAD_BODY));
    }
    let body = Limited::new(request.into_body(), MOST_BODY).collect();
    let body = match tokio::time::timeout(asking, body).await {
        Ok(Ok(body)) => body.to_bytes().to_vec(),
        Ok(Err(error)) => return Err(refused(HttpStatus::BadRequest, &format!("{UNREAD_BODY}: {error}"))),
        Err(elapsed) => return Err(refused(HttpStatus::BadRequest, &format!("{SLOW_BODY}: {elapsed}"))),
    };
    Ok(Inbound { path, body, reach })
}

async fn unless<Work: Future, Ending: Future>(work: Work, ending: Ending) -> Option<Work::Output> {
    let (mut work, mut ending) = (pin!(work), pin!(ending));
    poll_fn(|context| match work.as_mut().poll(context) {
        Poll::Ready(done) => Poll::Ready(Some(done)),
        Poll::Pending => ending.as_mut().poll(context).map(|_| None),
    })
    .await
}

impl Connection {
    async fn answer(&self, request: Request<Incoming>) -> Result<Answered, Answered> {
        let reach = allowed(&request, &self.reception.guard)?;
        let place = Arc::clone(&self.calls).try_acquire_owned();
        let place = place.map_err(|_full| refused(HttpStatus::Unavailable, BUSY))?;
        let asked = inbound(request, reach, self.waits.asking).await?;
        let handler = Arc::clone(&self.reception.handler);
        let mut leaving = self.leaving.clone();
        let working = tokio::task::spawn_blocking(move || {
            let answered = handler(&asked);
            drop(place);
            answered
        });
        match unless(working, leaving.wait_for(|left| *left)).await {
            Some(Ok(answered)) => Ok(answered),
            Some(Err(error)) => Err(refused(HttpStatus::Failed, &format!("the call broke off: {error}"))),
            None => Err(refused(HttpStatus::Failed, STOPPED_CALL)),
        }
    }

    async fn converse<Stream>(self, stream: Stream) -> io::Result<()>
    where
        Stream: AsyncRead + AsyncWrite + Unpin,
    {
        let DoorWaits { asking, taking, .. } = self.waits;
        let service = service_fn(move |request: Request<Incoming>| {
            let connection = self.clone();
            async move {
                let answered = match connection.admittance {
                    Admittance::Open => connection.answer(request).await.unwrap_or_else(|refusal| refusal),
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
            .header_read_timeout(asking);
        let stream = TokioIo::new(Taking::within(stream, taking));
        builder.serve_connection(stream, service).await.map_err(io::Error::other)
    }

    async fn admit(self, stream: TcpStream) -> io::Result<()> {
        let Some(presented) = self.reception.presented.clone() else {
            return self.converse(stream).await;
        };
        match welcomed(stream, &presented, self.waits.greeting).await? {
            Welcomed::Secured(secured) => self.converse(*secured).await,
            Welcomed::Plain(stream) => Self { admittance: Admittance::Plain, ..self }.converse(stream).await,
            Welcomed::Gone => Ok(()),
        }
    }

    pub(crate) async fn serve(self, stream: TcpStream, held: OwnedSemaphorePermit) {
        self.admit(stream).await.ok();
        drop(held);
    }
}

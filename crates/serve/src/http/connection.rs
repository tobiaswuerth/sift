use std::convert::Infallible;
use std::future::poll_fn;
use std::io;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::Poll;
use std::time::Duration;

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Body as _, Bytes, Incoming};
use hyper::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue, SERVER};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response};
use hyper_util::rt::{TokioIo, TokioTimer};
use sift_core::held::Asker;
use sift_core::num::wide;
use sift_engine::access::Granted;
use sift_tls::identity::Presented;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::{Sleep, sleep};

use crate::http::exchange::{
    Answered, CALL_HEADER, DOOR_SIGN, DoorCalls, Handler, HttpStatus, Inbound, JSON, MOST_BODY, STOP_PATH, Verifier,
    WITHDRAW_PATH, refused,
};
use crate::http::secured::{GREETING, Welcomed, welcomed};
use crate::http::taking::Taking;
use crate::wire::marks::{MARK_PATH, PULSE_PATH, marked};
use crate::wire::requests::ANSWER_HEADER;

const MOST_HEAD: usize = 16 << 10;
const ASKING: Duration = Duration::from_secs(5);
const TAKING: Duration = Duration::from_secs(20);
const DRAIN: Duration = Duration::from_secs(5);
const ACCEPT_PAUSE: Duration = Duration::from_millis(100);
const LINGER: Duration = Duration::from_secs(1);
const BEARER: &str = "Bearer ";
const BUSY: &str = "too many calls at once: try again";
const POST_ONLY: &str = "every call is a POST of JSON";
const SLOW_BODY: &str = "the body did not arrive in time";
const UNREAD_BODY: &str = "the body could not be read (give at most 1 MiB)";
const BROKEN_CALL: &str = "the call broke off by a fault of sift: make it again, and report it if it stays";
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
    pub linger: Duration,
}

impl Default for DoorWaits {
    fn default() -> Self {
        Self { pause: ACCEPT_PAUSE, greeting: GREETING, asking: ASKING, taking: TAKING, drain: DRAIN, linger: LINGER }
    }
}

#[derive(Clone)]
pub(crate) struct Reception {
    pub(crate) handler: Handler,
    pub(crate) guard: Verifier,
    pub(crate) presented: Option<Presented>,
    pub(crate) mark: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admittance {
    Open,
    Plain,
    Crowded,
}

#[derive(Clone)]
pub(crate) struct Connection {
    pub(crate) reception: Reception,
    pub(crate) admittance: Admittance,
    pub(crate) calls: Arc<Semaphore>,
    pub(crate) open: Arc<DoorCalls>,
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

fn token(request: &Request<Incoming>) -> Result<String, Answered> {
    if request.method() != Method::POST {
        return Err(refused(HttpStatus::MethodNotAllowed, POST_ONLY));
    }
    let given = request.headers().get(AUTHORIZATION).map(HeaderValue::as_bytes);
    let parted = given.and_then(|bytes| bytes.split_at_checked(BEARER.len()));
    let bearer = parted.filter(|(scheme, _)| scheme.eq_ignore_ascii_case(BEARER.as_bytes()));
    Ok(bearer.map_or_default(|(_, token)| String::from_utf8_lossy(token).into_owned()))
}

async fn aside<Done: Send + 'static>(work: impl FnOnce() -> Done + Send + 'static) -> Result<Done, Answered> {
    tokio::task::spawn_blocking(work).await.map_err(|_panicked| refused(HttpStatus::Failed, BROKEN_CALL))
}

async fn read(body: &mut Incoming, asking: Pin<&mut Sleep>) -> Result<Vec<u8>, Answered> {
    if body.size_hint().lower() > wide(MOST_BODY) {
        return Err(refused(HttpStatus::BadRequest, UNREAD_BODY));
    }
    match unless(Limited::new(body, MOST_BODY).collect(), asking).await {
        Some(Ok(read)) => Ok(read.to_bytes().to_vec()),
        Some(Err(error)) => Err(refused(HttpStatus::BadRequest, &format!("{UNREAD_BODY}: {error}"))),
        None => Err(refused(HttpStatus::BadRequest, SLOW_BODY)),
    }
}

async fn discard(body: &mut Incoming, asking: Pin<&mut Sleep>) {
    let discarding = async { while let Some(Ok(_piece)) = body.frame().await {} };
    unless(discarding, asking).await;
}

async fn unless<Work: Future, Ending: Future>(work: Work, ending: Ending) -> Option<Work::Output> {
    let (mut work, mut ending) = (pin!(work), pin!(ending));
    poll_fn(|context| match work.as_mut().poll(context) {
        Poll::Ready(done) => Poll::Ready(Some(done)),
        Poll::Pending => ending.as_mut().poll(context).map(|_| None),
    })
    .await
}

fn header(request: &Request<Incoming>, name: &str) -> Option<String> {
    let given = request.headers().get(name)?;
    Some(String::from_utf8_lossy(given.as_bytes()).into_owned())
}

impl Connection {
    fn shown(&self, request: &Request<Incoming>) -> Option<Answered> {
        let got = |path: &str| request.method() == Method::GET && request.uri().path() == path;
        if got(PULSE_PATH) && self.admittance != Admittance::Plain {
            return Some(Answered { status: HttpStatus::Ok, body: Vec::new() });
        }
        let mark = self.reception.mark.as_ref().filter(|_| got(MARK_PATH))?;
        Some(Answered { status: HttpStatus::Ok, body: marked(mark) })
    }

    async fn answer(&self, mut request: Request<Incoming>) -> Answered {
        if let Some(mark) = self.shown(&request) {
            return mark;
        }
        let mut asking = pin!(sleep(self.waits.asking));
        let answered = match self.admittance {
            Admittance::Open => self.called(&mut request, asking.as_mut()).await,
            Admittance::Plain => Err(refused(HttpStatus::BadRequest, TLS_ONLY)),
            Admittance::Crowded => Err(refused(HttpStatus::Unavailable, BUSY)),
        };
        if answered.is_err() {
            discard(request.body_mut(), asking).await;
        }
        answered.unwrap_or_else(|refusal| refusal)
    }

    fn place(&self, path: &str, reach: &Granted) -> Result<Option<OwnedSemaphorePermit>, Answered> {
        if path == STOP_PATH && matches!(reach, Granted::Everything) {
            return Ok(None);
        }
        let taken = Arc::clone(&self.calls).try_acquire_owned();
        taken.map(Some).map_err(|_full| refused(HttpStatus::Unavailable, BUSY))
    }

    async fn called(&self, request: &mut Request<Incoming>, asking: Pin<&mut Sleep>) -> Result<Answered, Answered> {
        let (given, guard) = (token(request)?, Arc::clone(&self.reception.guard));
        let reach = aside(move || guard(&given)).await??;
        let (path, id) = (request.uri().path().to_owned(), header(request, CALL_HEADER));
        if path == WITHDRAW_PATH {
            return Ok(self.open.withdrawn(id.as_deref()));
        }
        let place = self.place(&path, &reach)?;
        let body = read(request.body_mut(), asking).await?;
        let asker = Asker::default();
        let _open = self.open.open(id.filter(|_| place.is_some()), &asker);
        let inbound = Inbound { path, body, reach, asker, answer: header(request, ANSWER_HEADER) };
        let handler = Arc::clone(&self.reception.handler);
        let mut leaving = self.leaving.clone();
        let working = aside(move || {
            let answered = handler(&inbound);
            drop(place);
            answered
        });
        let answered = unless(working, leaving.wait_for(|left| *left)).await;
        answered.unwrap_or_else(|| Err(refused(HttpStatus::Failed, STOPPED_CALL)))
    }

    async fn converse<Stream>(self, stream: Stream) -> io::Result<()>
    where
        Stream: AsyncRead + AsyncWrite + Unpin,
    {
        let DoorWaits { asking, taking, .. } = self.waits;
        let service = service_fn(move |request: Request<Incoming>| {
            let connection = self.clone();
            async move { Ok::<_, Infallible>(responded(connection.answer(request).await)) }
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

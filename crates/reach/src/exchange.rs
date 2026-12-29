use std::io::{self, Read};
use std::net::IpAddr;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::{Body, Bytes, Incoming};
use hyper::header::HOST;
use hyper::{Method, Request, Response};
use hyper_util::rt::TokioIo;
use sift_core::held::Asker;
use sift_core::time::{Clock, Deadline};
use sift_plan::hung::WORKER_SILENT;
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::Trusted;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::runtime::{Builder, Runtime};

use crate::dial::Dialer;
use crate::join::joined;
use crate::unanswered::{Unanswered, told, unanswered};

const UNHEARD: &str = "it did not answer in time";
const BODY_OVERLONG: &str = "length limit exceeded";

pub struct Header<'a> {
    pub name: &'static str,
    pub value: &'a str,
}

pub struct Outgoing<'a> {
    pub address: &'a str,
    pub host: &'a str,
    pub path: &'a str,
    pub headers: &'a [Header<'a>],
    pub posted: Option<&'a [u8]>,
}

#[derive(Clone, Copy)]
pub struct Patience {
    pub reach: Duration,
    pub greeting: Duration,
    pub answer: Duration,
}

pub const PULSE_EVERY: Duration = Duration::from_secs(1);
pub const PULSE_SILENT: Duration = WORKER_SILENT;

pub struct Pulse<'a> {
    pub every: Duration,
    pub silent: Duration,
    pub alive: &'a dyn Fn() -> bool,
}

pub struct Awaiting<'a> {
    pub patience: Patience,
    pub pulse: Option<Pulse<'a>>,
    pub asker: Option<&'a Asker>,
}

pub type Vouching<'a> = dyn Fn(IpAddr) -> Result<Option<Trusted>, Mistrust> + 'a;

impl Outgoing<'_> {
    fn request(&self) -> Result<Request<Full<Bytes>>, Unanswered> {
        let method = if self.posted.is_some() { Method::POST } else { Method::GET };
        let asking = Request::builder().method(method).uri(self.path).header(HOST, self.host);
        let asking = self.headers.iter().fold(asking, |asking, header| asking.header(header.name, header.value));
        let body = Full::new(Bytes::copy_from_slice(self.posted.unwrap_or_default()));
        asking.body(body).map_err(|error| Unanswered::Unwritten(error.to_string()))
    }
}

pub struct Responded {
    runtime: Runtime,
    response: Response<Incoming>,
    ready: Bytes,
    clock: Arc<dyn Clock>,
    until: Deadline,
    patience: Duration,
    silent: Option<Duration>,
}

async fn sent<Stream>(request: Request<Full<Bytes>>, stream: Stream) -> hyper::Result<Response<Incoming>>
where
    Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await?;
    tokio::spawn(connection);
    sender.send_request(request).await
}

pub fn responded(
    dialer: &Dialer,
    asked: &Outgoing<'_>,
    patience: Patience,
    vouching: &Vouching<'_>,
) -> Result<Responded, Unanswered> {
    awaited(dialer, asked, &Awaiting { patience, pulse: None, asker: None }, vouching)
}

pub fn awaited(
    dialer: &Dialer,
    asked: &Outgoing<'_>,
    awaiting: &Awaiting<'_>,
    vouching: &Vouching<'_>,
) -> Result<Responded, Unanswered> {
    let patience = awaiting.patience;
    let runtime = Builder::new_current_thread().enable_io().enable_time().build().map_err(Unanswered::Unreached)?;
    let stream = dialer.connected(asked.address, patience.reach).map_err(Unanswered::Unreached)?;
    let peer = stream.peer_addr().map_err(Unanswered::Unreached)?.ip();
    let trusted = vouching(peer).map_err(Unanswered::Ungreeted)?;
    let request = asked.request()?;
    let greeted = AtomicBool::new(trusted.is_none());
    let answering = async {
        stream.set_nonblocking(true).map_err(Unanswered::Unreached)?;
        let stream = TcpStream::from_std(stream).map_err(Unanswered::Unreached)?;
        let answered = if let Some(trusted) = trusted {
            let joining = joined(stream, &trusted, asked.address);
            let joined = tokio::time::timeout(patience.greeting, joining).await.map_err(|_late| Unanswered::Hushed)?;
            let secured = joined.map_err(Unanswered::Ungreeted)?;
            greeted.store(true, Ordering::Relaxed);
            sent(request, secured).await
        } else {
            sent(request, stream).await
        };
        answered.map_err(|error| unanswered(&error))
    };
    let begun = Deadline::within(dialer.clock.as_ref(), patience.answer);
    let mut answering = pin!(answering);
    let span = awaiting.pulse.as_ref().map_or(patience.answer, |pulse| pulse.every);
    let mut heard = dialer.clock.now();
    let response = loop {
        let waited = runtime.block_on(async { tokio::time::timeout(span, answering.as_mut()).await });
        let Some(pulse) = &awaiting.pulse else {
            let late = |_elapsed| if greeted.load(Ordering::Relaxed) { Unanswered::Late } else { Unanswered::Hushed };
            break waited.map_err(late)??;
        };
        if let Ok(answered) = waited {
            break answered?;
        } else if awaiting.asker.is_some_and(Asker::left) {
            return Err(Unanswered::Withdrawn);
        } else if (pulse.alive)() {
            heard = dialer.clock.now();
        } else if dialer.clock.now().since(heard) >= pulse.silent {
            return Err(Unanswered::Silent);
        }
    };
    let clock = Arc::clone(&dialer.clock);
    let silent = awaiting.pulse.as_ref().map(|pulse| pulse.silent);
    Ok(Responded { runtime, response, ready: Bytes::new(), clock, until: begun, patience: patience.answer, silent })
}

impl Responded {
    #[must_use]
    pub fn status(&self) -> u16 {
        self.response.status().as_u16()
    }

    #[must_use]
    pub fn header(&self, name: &str) -> Option<String> {
        self.response.headers().get(name).map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned())
    }

    #[must_use]
    pub fn promised(&self) -> u64 {
        self.response.body().size_hint().lower()
    }

    pub fn whole(mut self, most: usize) -> Result<Vec<u8>, Unanswered> {
        let mut body = Vec::new();
        loop {
            let left = self.silent.unwrap_or_else(|| self.until.left(self.clock.as_ref()));
            let framing = self.response.body_mut().frame();
            let next = self.runtime.block_on(async { tokio::time::timeout(left, framing).await });
            let late = |_elapsed| if self.silent.is_some() { Unanswered::Silent } else { Unanswered::Late };
            let Some(frame) = next.map_err(late)? else { return Ok(body) };
            let piece = frame.map_err(|error| unanswered(&error))?.into_data().unwrap_or_default();
            if body.len().saturating_add(piece.len()) > most {
                return Err(Unanswered::Overlong(BODY_OVERLONG.to_owned()));
            }
            body.extend_from_slice(&piece);
        }
    }
}

impl Read for Responded {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.ready.is_empty() {
            let body = self.response.body_mut();
            let next = self.runtime.block_on(async { tokio::time::timeout(self.patience, body.frame()).await });
            let frame = next.map_err(|_late| io::Error::new(io::ErrorKind::TimedOut, UNHEARD))?;
            let Some(frame) = frame else { return Ok(0) };
            self.ready = frame.map_err(|error| io::Error::other(told(&error)))?.into_data().unwrap_or_default();
        }
        let count = self.ready.len().min(buf.len());
        let taken = self.ready.split_to(count);
        for (slot, byte) in buf.iter_mut().zip(taken.iter()) {
            *slot = *byte;
        }
        Ok(count)
    }
}

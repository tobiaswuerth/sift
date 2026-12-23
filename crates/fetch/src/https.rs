use std::fmt;
use std::io::{self, Read};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

use http_body_util::{BodyExt, Empty};
use hyper::body::{Bytes, Incoming};
use hyper::header::{
    ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_LENGTH, CONTENT_RANGE, HOST, LOCATION, RANGE, USER_AGENT,
};
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use sift_tls::mistrust::Mistrust;
use sift_tls::trust::{Trusted, broken, named};
use tokio::runtime::Runtime;
use tokio_rustls::TlsConnector;

use crate::transport::{Arrival, Download, Hurdle, SECURE, Served, Transport, Unreached};
use crate::unfetched::Unfetched;

pub const CLIENT: &str = concat!("sift/", env!("CARGO_PKG_VERSION"));
const HTTPS_PORT: &str = "443";
const HTTPS_REACH: Duration = Duration::from_secs(10);
const PLAIN_BYTES: &str = "identity";
const LONGEST_CODING: usize = 32;
const NO_HTTPS: &str = "it is no HTTPS address";
const NO_ADDRESS: &str = "the name leads to no address";
const NO_ANSWER: &str = "it did not answer in time";
const NO_CONNECTION: &str = "no connection was made";

pub struct Https {
    trusted: Trusted,
    client: String,
}

struct Hosted<'a> {
    host: &'a str,
    reach: String,
    path: &'a str,
}

impl Hosted<'_> {
    fn unreached(&self, cause: &dyn fmt::Display) -> Unreached {
        Unreached { hurdle: Hurdle::Network, host: self.host.to_owned(), cause: cause.to_string() }
    }

    fn ungreeted(&self, mistrust: &Mistrust) -> Unreached {
        Unreached { hurdle: Hurdle::Greeting, ..self.unreached(mistrust) }
    }
}

fn place(address: &str) -> Option<Hosted<'_>> {
    let rest = address.strip_prefix(SECURE)?;
    let (host, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
    let ported = host.rsplit_once(':').is_some_and(|(_name, port)| port.bytes().all(|digit| digit.is_ascii_digit()));
    let reach = if ported { host.to_owned() } else { format!("{host}:{HTTPS_PORT}") };
    (!host.is_empty()).then_some(Hosted { host, reach, path })
}

fn connected(reach: &str) -> io::Result<tokio::net::TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, NO_ADDRESS);
    for found in reach.to_socket_addrs()? {
        match TcpStream::connect_timeout(&found, HTTPS_REACH) {
            Ok(stream) => {
                stream.set_nonblocking(true)?;
                return tokio::net::TcpStream::from_std(stream);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

struct Ranged {
    from: u64,
    last: Option<u64>,
    total: Option<u64>,
}

fn figure(written: &str) -> Option<u64> {
    let figures = written.trim();
    let digits = !figures.is_empty() && figures.bytes().all(|digit| digit.is_ascii_digit());
    digits.then(|| figures.parse().unwrap_or(u64::MAX))
}

fn ranged(written: &str) -> Option<Ranged> {
    let (first, rest) = written.strip_prefix("bytes ")?.split_once('-')?;
    let (last, total) = rest.split_once('/').unwrap_or((rest, ""));
    Some(Ranged { from: figure(first)?, last: figure(last), total: figure(total) })
}

fn sized(claims: [Option<u64>; 3], asked: &Download<'_>, fitting: Served) -> Served {
    let other = claims.into_iter().flatten().find(|said| *said != asked.length);
    other.map_or(fitting, |said| Served::Missized { said })
}

fn answered(response: &Response<Incoming>, asked: &Download<'_>) -> Served {
    let header =
        |name| response.headers().get(name).map(|value| String::from_utf8_lossy(value.as_bytes()).into_owned());
    let status = response.status();
    let refused = Served::Refused(status.as_u16());
    if status != StatusCode::OK && status != StatusCode::PARTIAL_CONTENT {
        return header(LOCATION).filter(|_| status.is_redirection()).map_or(refused, Served::Moved);
    }
    let coded = header(CONTENT_ENCODING).filter(|coding| !coding.trim().eq_ignore_ascii_case(PLAIN_BYTES));
    if let Some(coding) = coded {
        return Served::Encoded(coding.chars().filter(char::is_ascii_graphic).take(LONGEST_CODING).collect());
    }
    let stated = header(CONTENT_LENGTH).as_deref().and_then(figure);
    if status == StatusCode::OK {
        return sized([stated, None, None], asked, Served::Whole);
    }
    let Some(range) = header(CONTENT_RANGE).as_deref().and_then(ranged) else { return refused };
    let ends = range.last.map(|last| last.saturating_add(1));
    let adds = stated.map(|rest| range.from.saturating_add(rest));
    sized([range.total, ends, adds], asked, Served::Part { from: range.from })
}

struct Flowing {
    runtime: Runtime,
    body: Incoming,
    ready: Bytes,
    patience: Duration,
}

impl Read for Flowing {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.ready.is_empty() {
            let next = self.runtime.block_on(async { tokio::time::timeout(self.patience, self.body.frame()).await });
            let frame = next.map_err(|_late| io::Error::new(io::ErrorKind::TimedOut, NO_ANSWER))?;
            let Some(frame) = frame else { return Ok(0) };
            self.ready = frame.map_err(io::Error::other)?.into_data().unwrap_or_default();
        }
        let count = self.ready.len().min(buf.len());
        let taken = self.ready.split_to(count);
        for (slot, byte) in buf.iter_mut().zip(taken.iter()) {
            *slot = *byte;
        }
        Ok(count)
    }
}

impl Https {
    #[must_use]
    pub fn new(trusted: Trusted, client: &str) -> Self {
        Self { trusted, client: client.to_owned() }
    }

    pub fn platform(client: &str) -> Result<Self, Unfetched> {
        let trusted = Trusted::platform().map_err(|mistrust| Unfetched::Rootless(mistrust.to_string()))?;
        Ok(Self::new(trusted, client))
    }

    fn request(&self, found: &Hosted<'_>, from: u64) -> hyper::http::Result<Request<Empty<Bytes>>> {
        let asking = Request::get(found.path)
            .header(HOST, found.host)
            .header(USER_AGENT, &self.client)
            .header(ACCEPT_ENCODING, PLAIN_BYTES);
        let asking = if from > 0 { asking.header(RANGE, format!("bytes={from}-")) } else { asking };
        asking.body(Empty::new())
    }

    async fn sent(
        &self,
        found: &Hosted<'_>,
        from: u64,
        stream: tokio::net::TcpStream,
    ) -> Result<Response<Incoming>, Unreached> {
        let name = named(&found.reach).map_err(|mistrust| found.ungreeted(&mistrust))?;
        let greeting = TlsConnector::from(self.trusted.config()).connect(name, stream).await;
        let secured = greeting.map_err(|error| found.ungreeted(&broken(&error)))?;
        let shaken = hyper::client::conn::http1::handshake(TokioIo::new(secured)).await;
        let (mut sender, connection) = shaken.map_err(|error| found.unreached(&error))?;
        tokio::spawn(connection);
        let request = self.request(found, from).map_err(|error| found.unreached(&error))?;
        sender.send_request(request).await.map_err(|error| found.unreached(&error))
    }

    fn arrived(&self, found: &Hosted<'_>, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let built = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build();
        let runtime = built.map_err(|error| found.unreached(&error))?;
        let reached = {
            let _entered = runtime.enter();
            connected(&found.reach)
        };
        let stream = reached.map_err(|error| found.unreached(&format_args!("{NO_CONNECTION}: {error}")))?;
        let greeted = runtime
            .block_on(async { tokio::time::timeout(asked.patience, self.sent(found, asked.from, stream)).await });
        let response = greeted.map_err(|_late| found.unreached(&NO_ANSWER))??;
        let answered = answered(&response, asked);
        let body = Flowing { runtime, body: response.into_body(), ready: Bytes::new(), patience: asked.patience };
        Ok(Arrival { answered, body: Box::new(body) })
    }
}

impl Transport for Https {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let Some(found) = place(asked.address) else {
            let host = asked.address.to_owned();
            return Err(Unreached { hurdle: Hurdle::Network, host, cause: NO_HTTPS.to_owned() });
        };
        self.arrived(&found, asked)
    }
}

pub fn secure() -> Result<Box<dyn Transport>, Unfetched> {
    Ok(Box::new(Https::platform(CLIENT)?))
}

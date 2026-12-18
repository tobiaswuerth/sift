use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use sift_core::num::{far, wide};
use sift_core::text::told;
use sift_core::time::{Clock, Deadline};
use sift_sched::pool::spawned;

const MOST_HEAD: u64 = 16 << 10;
const MOST_BODY: u64 = 1 << 20;
const MOST_ANSWER: u64 = 64 << 20;
const MOST_OPEN: usize = 64;
/// The time a caller has to send its whole request, and a door to send its whole answer, however the bytes trickle.
const ASKING: Duration = Duration::from_secs(5);
const ANSWERING: Duration = Duration::from_secs(60);
const REACH: Duration = Duration::from_secs(2);
const LINGER: Duration = Duration::from_secs(1);
const BUSY: Duration = Duration::from_millis(100);

pub(crate) struct Asked {
    pub(crate) path: String,
    pub(crate) bearer: String,
    pub(crate) body: Vec<u8>,
}

/// The statuses a door answers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Ok,
    BadRequest,
    Unauthorized,
    NotFound,
    MethodNotAllowed,
    Busy,
}

impl Status {
    const fn line(self) -> (u16, &'static str) {
        match self {
            Self::Ok => (200, "OK"),
            Self::BadRequest => (400, "Bad Request"),
            Self::Unauthorized => (401, "Unauthorized"),
            Self::NotFound => (404, "Not Found"),
            Self::MethodNotAllowed => (405, "Method Not Allowed"),
            Self::Busy => (503, "Service Unavailable"),
        }
    }
}

/// What a door answers a call.
pub(crate) struct Answered {
    pub(crate) status: Status,
    pub(crate) body: Vec<u8>,
}

/// What another engine's door answered a call of this one.
pub(crate) struct Received {
    pub(crate) status: u16,
    pub(crate) body: Vec<u8>,
}

pub(crate) type Handler = Arc<dyn Fn(&Asked) -> Answered + Send + Sync>;

#[derive(Debug)]
pub(crate) enum Posted {
    /// No connection could be made.
    Unreachable(String),
    /// The other side closed the connection before it began to answer, as an engine that ends does.
    Gone(String),
    /// The call or its answer failed otherwise.
    Failed(String),
}

struct Head {
    first: String,
    length: u64,
    bearer: String,
}

/// A call being served: counted as open while it lives, so that a call whose thread did not start is not left counted.
struct Counted(Arc<AtomicUsize>);

impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

pub(crate) fn accepting(
    listener: TcpListener,
    handler: Handler,
    stop: Arc<AtomicBool>,
    clock: Arc<dyn Clock>,
) -> io::Result<Arc<AtomicUsize>> {
    let open = Arc::new(AtomicUsize::new(0));
    let counting = Arc::clone(&open);
    spawned("sift-door", move || {
        for stream in listener.incoming() {
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let Ok(stream) = stream else { continue };
            if open.fetch_add(1, Ordering::SeqCst) >= MOST_OPEN {
                open.fetch_sub(1, Ordering::SeqCst);
                let refused = Answered {
                    status: Status::Busy,
                    body: b"{\"error\":\"too many calls at once: try again\"}".to_vec(),
                };
                answer(&stream, &refused, (BUSY, clock.as_ref())).ok();
                continue;
            }
            let (handler, counted, clock) = (Arc::clone(&handler), Counted(Arc::clone(&open)), Arc::clone(&clock));
            spawned("sift-call", move || {
                exchanged(&stream, handler.as_ref(), clock.as_ref()).ok();
                drop(counted);
            })
            .ok();
        }
    })
    .map(|_| counting)
}

fn exchanged(
    stream: &TcpStream,
    handler: &(dyn Fn(&Asked) -> Answered + Send + Sync),
    clock: &dyn Clock,
) -> io::Result<()> {
    let mut reader = BufReader::new(Timed::within(stream, (ASKING, clock)));
    let answered = match head(&mut reader, MOST_BODY) {
        Ok(head) => match asked(&mut reader, head) {
            Ok(asked) => handler(&asked),
            Err(answered) => answered,
        },
        Err(reason) => refused(Status::BadRequest, &reason),
    };
    answer(stream, &answered, (LINGER, clock))
}

fn asked(reader: &mut impl Read, head: Head) -> Result<Asked, Answered> {
    let mut parts = head.first.split(' ');
    let (method, path, version) = (parts.next(), parts.next(), parts.next());
    if version != Some("HTTP/1.1") && version != Some("HTTP/1.0") || parts.next().is_some() {
        return Err(refused(Status::BadRequest, "the request line is not METHOD PATH HTTP/1.1"));
    }
    if method != Some("POST") {
        return Err(refused(Status::MethodNotAllowed, "every call is a POST of JSON"));
    }
    let mut body = vec![0; far(head.length)];
    reader
        .read_exact(&mut body)
        .map_err(|_| refused(Status::BadRequest, "the body is shorter than its Content-Length"))?;
    Ok(Asked { path: path.unwrap_or_default().to_owned(), bearer: head.bearer, body })
}

fn head(reader: &mut impl BufRead, most: u64) -> Result<Head, String> {
    let mut limited = reader.take(MOST_HEAD);
    let mut lines = Vec::new();
    loop {
        let mut line = Vec::new();
        let read = limited.read_until(b'\n', &mut line).map_err(told)?;
        if read == 0 || !line.ends_with(b"\r\n") {
            return Err("the head ended early, was too long or did not end its lines with CRLF".to_owned());
        }
        line.truncate(line.len() - 2);
        if line.is_empty() {
            break;
        }
        lines.push(String::from_utf8(line).map_err(|_| "a head line is not UTF-8".to_owned())?);
    }
    let (first, fields) = lines.split_first().ok_or("the head is empty")?;
    let mut head = Head { first: first.clone(), length: 0, bearer: String::new() };
    let mut lengths = 0;
    for field in fields {
        let (name, value) = field.split_once(':').ok_or("a head field holds no colon")?;
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        match name.as_str() {
            "content-length" => {
                lengths += 1;
                head.length = value.parse().map_err(|_| "Content-Length is not a number")?;
            }
            "transfer-encoding" => return Err("Transfer-Encoding is not accepted: send a Content-Length".to_owned()),
            "authorization" => value.strip_prefix("Bearer ").unwrap_or_default().clone_into(&mut head.bearer),
            _ => {}
        }
    }
    if lengths > 1 || head.length > most {
        return Err(format!("give one Content-Length of at most {most} bytes"));
    }
    Ok(head)
}

pub(crate) fn refused(status: Status, reason: &str) -> Answered {
    Answered { status, body: crate::json::replies::refused(reason).to_string().into_bytes() }
}

fn answer(stream: &TcpStream, answered: &Answered, (linger, clock): Within<'_>) -> io::Result<()> {
    let (code, reason) = answered.status.line();
    let head = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        answered.body.len()
    );
    let mut sent = Timed::within(stream, (ANSWERING, clock));
    sent.write_all(head.as_bytes())?;
    sent.write_all(&answered.body)?;
    sent.flush()?;
    stream.shutdown(Shutdown::Write)?;
    // What the caller still sends is read and dropped: closing a socket with unread input resets it, and the caller
    // would see the reset instead of the answer.
    io::copy(&mut Timed::within(stream, (linger, clock)).take(MOST_BODY), &mut io::sink()).ok();
    Ok(())
}

/// A span of time measured by a clock.
pub(crate) type Within<'a> = (Duration, &'a dyn Clock);

/// A stream read and written until a deadline: each call gets only the time left, so trickling bytes cannot stretch
/// an exchange.
struct Timed<'a> {
    stream: &'a TcpStream,
    deadline: Deadline,
    clock: &'a dyn Clock,
}

impl<'a> Timed<'a> {
    fn within(stream: &'a TcpStream, (span, clock): Within<'a>) -> Self {
        Self { stream, deadline: Deadline::within(clock, span), clock }
    }

    fn left(&self) -> io::Result<Duration> {
        let left = self.deadline.left(self.clock);
        if left.is_zero() { Err(io::Error::new(io::ErrorKind::TimedOut, "its time ran out")) } else { Ok(left) }
    }
}

impl Read for Timed<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        (&mut &*self.stream).read(buffer)
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        (&mut &*self.stream).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        (&mut &*self.stream).flush()
    }
}

/// A call broken off before any answer: an engine that went away (reset, aborted, closed) took nothing in hand,
/// so the call may be made again elsewhere; any other failure is reported.
fn broken(address: &str, error: &io::Error) -> Posted {
    let gone = matches!(
        error.kind(),
        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted | io::ErrorKind::BrokenPipe
    );
    let said = format!("{address} broke off the call: {error}");
    if gone { Posted::Gone(said) } else { Posted::Failed(said) }
}

pub(crate) fn post(
    address: &str,
    (path, token): (&str, &str),
    body: &[u8],
    (wait, clock): Within<'_>,
) -> Result<Received, Posted> {
    let unreachable = |error: io::Error| Posted::Unreachable(format!("{address} could not be reached: {error}"));
    let found = address.to_socket_addrs().map_err(unreachable)?.collect::<Vec<_>>();
    let mut stream = Err(Posted::Unreachable(format!("{address} names no machine: write host:port")));
    for place in found {
        stream = TcpStream::connect_timeout(&place, REACH.min(wait).max(Duration::from_millis(1))).map_err(unreachable);
        if stream.is_ok() {
            break;
        }
    }
    let stream = stream?;
    let failed = |error: io::Error| broken(address, &error);
    let request = format!(
        "POST {path} HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut sent = Timed::within(&stream, (ASKING, clock));
    sent.write_all(request.as_bytes()).and_then(|()| sent.write_all(body)).map_err(failed)?;
    let mut reader = BufReader::new(Timed::within(&stream, (wait.max(Duration::from_millis(1)), clock)));
    match reader.fill_buf() {
        Ok([]) => return Err(Posted::Gone(format!("{address} closed the call before answering"))),
        Err(error) if matches!(error.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
            return Err(Posted::Failed(format!("{address} did not answer within {} ms", wait.as_millis())));
        }
        Err(error) => return Err(broken(address, &error)),
        Ok(_) => {}
    }
    let head = head(&mut reader, MOST_ANSWER)
        .map_err(|reason| Posted::Failed(format!("{address} answered oddly: {reason}")))?;
    let status = head.first.split(' ').nth(1).and_then(|status| status.parse().ok());
    let status = status.ok_or_else(|| Posted::Failed(format!("{address} answered without a status")))?;
    let mut answer = Vec::new();
    reader.take(head.length).read_to_end(&mut answer).map_err(failed)?;
    if wide(answer.len()) < head.length {
        return Err(Posted::Failed(format!("{address} broke off its answer")));
    }
    Ok(Received { status, body: answer })
}

#[must_use]
pub(crate) fn same(one: &str, other: &str) -> bool {
    let differ = one.bytes().zip(other.bytes()).fold(0_u8, |differ, (one, other)| differ | (one ^ other));
    !one.is_empty() && wide(one.len()) == wide(other.len()) && differ == 0
}

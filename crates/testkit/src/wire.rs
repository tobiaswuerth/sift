use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::ops::Deref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::far;

use crate::listen::{Acceptor, Guard};

const HEAD_END: &[u8] = b"\r\n\r\n";
const WIRE_PATIENCE: Duration = Duration::from_secs(5);
const ASKED_MARK: &str = "/v1/mark";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn parsed(raw: &[u8]) -> io::Result<Response> {
    let end =
        raw.windows(4).position(|window| window == HEAD_END).ok_or_else(|| io::Error::other("no head came back"))?;
    let head = String::from_utf8_lossy(raw.get(..end).unwrap_or_default()).into_owned();
    let status = head.split(' ').nth(1).and_then(|status| status.parse().ok());
    let status = status.ok_or_else(|| io::Error::other(format!("no status in `{head}`")))?;
    Ok(Response { status, body: raw.get(end.saturating_add(HEAD_END.len())..).unwrap_or_default().to_vec() })
}

pub fn exchange(address: &str, bytes: &[u8]) -> io::Result<Response> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(WIRE_PATIENCE))?;
    stream.set_write_timeout(Some(WIRE_PATIENCE))?;
    stream.write_all(bytes)?;
    stream.shutdown(Shutdown::Write)?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    parsed(&raw)
}

pub fn request(address: &str, path: &str, token: Option<&str>, body: &str) -> io::Result<Response> {
    let bearer = token.map_or_else(String::new, |token| format!("Authorization: Bearer {token}\r\n"));
    let head = format!("POST {path} HTTP/1.1\r\nHost: {address}\r\n{bearer}Content-Length: {}\r\n\r\n", body.len());
    exchange(address, format!("{head}{body}").as_bytes())
}

pub struct Route {
    pub path: &'static str,
    pub status: u16,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub path: String,
    pub bearer: String,
    pub answer: Option<String>,
    pub body: String,
}

#[derive(Clone, Default)]
pub struct Log(Arc<Mutex<Vec<Seen>>>);

impl Log {
    fn push(&self, call: Seen) {
        locked(&self.0).push(call);
    }

    #[must_use]
    pub fn seen(&self) -> Vec<Seen> {
        locked(&self.0).clone()
    }
}

pub struct Fixed {
    pub address: String,
    pub guard: Guard,
    pub log: Log,
}

impl Fixed {
    pub fn start(routes: Vec<Route>) -> io::Result<Self> {
        Self::slow(routes, Duration::ZERO)
    }

    pub fn slow(routes: Vec<Route>, pause: Duration) -> io::Result<Self> {
        let log = Log::default();
        let record = log.clone();
        let Acceptor { address, guard } = Acceptor::start(move |stream| {
            answer(&stream, &routes, &record, pause).ok();
        })?;
        Ok(Self { address, guard, log })
    }

    #[must_use]
    pub fn seen(&self) -> Vec<Seen> {
        self.log.seen()
    }
}

fn heard(stream: &TcpStream) -> io::Result<Seen> {
    stream.set_read_timeout(Some(WIRE_PATIENCE))?;
    let mut reader = BufReader::new(stream);
    let (mut first, mut bearer, mut length) = (String::new(), String::new(), 0);
    let mut answer = None;
    reader.read_line(&mut first)?;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let line = line.trim_end();
        let Some((name, value)) = line.split_once(':') else { break };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "authorization" => value.trim().strip_prefix("Bearer ").unwrap_or_default().clone_into(&mut bearer),
            "sift-answer" => answer = Some(value.trim().to_owned()),
            _ => {}
        }
    }
    let mut body = vec![0; far(length)];
    reader.read_exact(&mut body)?;
    let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
    Ok(Seen { path, bearer, answer, body: String::from_utf8_lossy(&body).into_owned() })
}

fn answer(stream: &TcpStream, routes: &[Route], log: &Log, pause: Duration) -> io::Result<()> {
    let call = heard(stream)?;
    let path = call.path.clone();
    log.push(call);
    std::thread::sleep(pause);
    let route = routes.iter().find(|route| route.path == path);
    let (status, body) =
        route.map_or((404, "{\"error\":\"no such route\"}"), |route| (route.status, route.body.as_str()));
    let head = format!(
        "HTTP/1.1 {status} X\r\nServer: sift\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let mut out = stream;
    out.write_all(head.as_bytes())?;
    out.write_all(body.as_bytes())?;
    out.flush()
}

#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&locked(&self.0)).into_owned()
    }
}

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        locked(&self.0).extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub struct Canned(Acceptor);

impl Deref for Canned {
    type Target = Acceptor;

    fn deref(&self) -> &Acceptor {
        &self.0
    }
}

impl Canned {
    pub fn start(reply: Vec<u8>, hold: Duration) -> io::Result<Self> {
        Acceptor::start(move |stream| {
            answer_late(&stream, &reply, hold).ok();
        })
        .map(Self)
    }

    pub fn marked(mark: &str, reply: Vec<u8>, hold: Duration) -> io::Result<Self> {
        let body = format!("{{\"mark\":\"{mark}\"}}");
        let head = format!("HTTP/1.1 200 OK\r\nServer: sift\r\nContent-Length: {}\r\n\r\n", body.len());
        let shown = format!("{head}{body}").into_bytes();
        Acceptor::start(move |stream| {
            answer_with_mark(&stream, &shown, &reply, hold).ok();
        })
        .map(Self)
    }
}

fn answer_with_mark(stream: &TcpStream, shown: &[u8], reply: &[u8], hold: Duration) -> io::Result<()> {
    let marking = heard(stream)?.path == ASKED_MARK;
    let mut out = stream;
    out.write_all(if marking { shown } else { reply })?;
    out.flush()?;
    std::thread::sleep(if marking { Duration::ZERO } else { hold });
    Ok(())
}

fn answer_late(stream: &TcpStream, reply: &[u8], hold: Duration) -> io::Result<()> {
    heard(stream)?;
    let mut out = stream;
    out.write_all(reply)?;
    out.flush()?;
    std::thread::sleep(hold);
    Ok(())
}

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::far;

const PATIENCE: Duration = Duration::from_secs(5);

/// A free loopback address: a listener is bound once to find a port and released again.
pub fn free_address() -> io::Result<String> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.to_string())
}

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
        raw.windows(4).position(|window| window == b"\r\n\r\n").ok_or_else(|| io::Error::other("no head came back"))?;
    let head = String::from_utf8_lossy(raw.get(..end).unwrap_or_default()).into_owned();
    let status = head.split(' ').nth(1).and_then(|status| status.parse().ok());
    let status = status.ok_or_else(|| io::Error::other(format!("no status in `{head}`")))?;
    Ok(Response { status, body: raw.get(end + 4..).unwrap_or_default().to_vec() })
}

/// Sends `bytes` as they are, closes the sending side and reads the whole answer.
pub fn exchange(address: &str, bytes: &[u8]) -> io::Result<Response> {
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(PATIENCE))?;
    stream.set_write_timeout(Some(PATIENCE))?;
    stream.write_all(bytes)?;
    stream.shutdown(Shutdown::Write)?;
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw)?;
    parsed(&raw)
}

/// A well-formed POST of `body`, with a bearer token when one is given.
pub fn request(address: &str, path: &str, token: Option<&str>, body: &str) -> io::Result<Response> {
    let bearer = token.map_or_else(String::new, |token| format!("Authorization: Bearer {token}\r\n"));
    let head = format!("POST {path} HTTP/1.1\r\nHost: {address}\r\n{bearer}Content-Length: {}\r\n\r\n", body.len());
    exchange(address, format!("{head}{body}").as_bytes())
}

/// A JSON route of a fixed server: a call to `path` is answered with `status` and `body`.
pub struct Route {
    pub path: &'static str,
    pub status: u16,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub path: String,
    pub bearer: String,
    pub body: String,
}

/// A thread that answers every POST with the fixed body of its route, and records what it was asked.
pub struct Fixed {
    pub address: String,
    seen: Arc<Mutex<Vec<Seen>>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Fixed {
    pub fn start(routes: Vec<Route>) -> io::Result<Self> {
        Self::slow(routes, Duration::ZERO)
    }

    /// As `start`, with every answer held back by `pause` and every call served in a thread of its own.
    pub fn slow(routes: Vec<Route>, pause: Duration) -> io::Result<Self> {
        let routes = Arc::new(routes);
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?.to_string();
        let (seen, stop) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
        let (record, halt) = (Arc::clone(&seen), Arc::clone(&stop));
        let thread = std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if halt.load(Ordering::SeqCst) {
                    return;
                }
                let (routes, record) = (Arc::clone(&routes), Arc::clone(&record));
                std::thread::spawn(move || answered(&stream, &routes, &record, pause).ok());
            }
        });
        Ok(Self { address, seen, stop, thread: Some(thread) })
    }

    #[must_use]
    pub fn seen(&self) -> Vec<Seen> {
        locked(&self.seen).clone()
    }
}

impl Drop for Fixed {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        TcpStream::connect(&self.address).ok();
        self.thread.take().into_iter().for_each(|thread| {
            thread.join().ok();
        });
    }
}

/// Reads the head and the body of one call.
fn heard(stream: &TcpStream) -> io::Result<Seen> {
    stream.set_read_timeout(Some(PATIENCE))?;
    let mut reader = BufReader::new(stream);
    let (mut first, mut bearer, mut length) = (String::new(), String::new(), 0);
    reader.read_line(&mut first)?;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let line = line.trim_end();
        let Some((name, value)) = line.split_once(':') else { break };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = value.trim().parse().unwrap_or(0),
            "authorization" => value.trim().strip_prefix("Bearer ").unwrap_or_default().clone_into(&mut bearer),
            _ => {}
        }
    }
    let mut body = vec![0; far(length)];
    reader.read_exact(&mut body)?;
    let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
    Ok(Seen { path, bearer, body: String::from_utf8_lossy(&body).into_owned() })
}

fn answered(stream: &TcpStream, routes: &[Route], seen: &Mutex<Vec<Seen>>, pause: Duration) -> io::Result<()> {
    let call = heard(stream)?;
    let path = call.path.clone();
    locked(seen).push(call);
    std::thread::sleep(pause);
    let route = routes.iter().find(|route| route.path == path);
    let (status, body) =
        route.map_or((404, "{\"error\":\"no such route\"}"), |route| (route.status, route.body.as_str()));
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let mut out = stream;
    out.write_all(head.as_bytes())?;
    out.write_all(body.as_bytes())?;
    out.flush()
}

/// A writer whose bytes can be read while it is held elsewhere.
#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    #[must_use]
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&locked(&self.0)).into_owned()
    }
}

impl Write for Shared {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        locked(&self.0).extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A thread that reads every call and answers it with the same bytes, as they are, and then keeps the connection open
/// for `hold` before it closes it: for a client that must cope with an answer that is odd or breaks off.
pub struct Canned {
    pub address: String,
    stop: Arc<AtomicBool>,
}

impl Canned {
    pub fn start(reply: Vec<u8>, hold: Duration) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?.to_string();
        let (stop, reply) = (Arc::new(AtomicBool::new(false)), Arc::new(reply));
        let stopped = Arc::clone(&stop);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let reply = Arc::clone(&reply);
                std::thread::spawn(move || held(&stream, &reply, hold).ok());
            }
        });
        Ok(Self { address, stop })
    }
}

impl Drop for Canned {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        TcpStream::connect(&self.address).ok();
    }
}

fn held(stream: &TcpStream, reply: &[u8], hold: Duration) -> io::Result<()> {
    heard(stream)?;
    let mut out = stream;
    out.write_all(reply)?;
    out.flush()?;
    std::thread::sleep(hold);
    Ok(())
}

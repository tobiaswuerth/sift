use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};

const CUT_NOTICED: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub struct Hurry {
    pub clock: Arc<dyn Clock>,
    pub deadline: Deadline,
}

impl Hurry {
    pub(crate) fn left(&self) -> io::Result<Option<Duration>> {
        let left = self.deadline.left(self.clock.as_ref());
        if left.is_zero() { Err(ErrorKind::TimedOut.into()) } else { Ok(Some(left)) }
    }
}

pub(crate) fn timely(error: io::Error) -> io::Error {
    if error.kind() == ErrorKind::WouldBlock { ErrorKind::TimedOut.into() } else { error }
}

pub(crate) enum SocketWait {
    Hurried(Hurry),
    Idle(Option<Duration>),
}

pub struct Socket {
    stream: TcpStream,
    waiting: Mutex<SocketWait>,
}

impl Socket {
    pub(crate) const fn new(stream: TcpStream, waiting: SocketWait) -> Self {
        Self { stream, waiting: Mutex::new(waiting) }
    }

    fn most(&self) -> io::Result<Option<Duration>> {
        match &*locked(&self.waiting) {
            SocketWait::Hurried(hurry) => hurry.left(),
            SocketWait::Idle(most) => Ok(*most),
        }
    }

    pub(crate) fn arriving(&self, into: &mut [u8]) -> io::Result<usize> {
        let mut stream = &self.stream;
        let mut left = self.most()?.unwrap_or(Duration::MAX);
        loop {
            let look = left.min(CUT_NOTICED);
            if look.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            stream.set_read_timeout(Some(look))?;
            match stream.peek(&mut [0]).and_then(|_waiting| stream.read(into)).map_err(timely) {
                Err(error) if error.kind() == ErrorKind::TimedOut => {
                    left = left.saturating_sub(look).min(self.most()?.unwrap_or(Duration::MAX));
                }
                arrived => return arrived,
            }
        }
    }

    pub(crate) fn say(&self, bytes: &[u8]) -> io::Result<()> {
        let mut stream = &self.stream;
        stream.write_all(bytes).map_err(timely).inspect_err(|_cut_short| self.shut(Shutdown::Write))
    }

    fn settle(&self, idle: Option<Duration>, reply: Option<Duration>) -> io::Result<()> {
        *locked(&self.waiting) = SocketWait::Idle(idle);
        self.stream.set_write_timeout(reply)
    }

    fn shut(&self, sides: Shutdown) {
        drop(self.stream.shutdown(sides));
    }
}

pub trait Link: Read + Write + Clone + Send + Sync + 'static {
    fn socket(&self) -> &Socket;

    fn settle(&self, idle: Option<Duration>, reply: Option<Duration>) -> io::Result<()> {
        self.socket().settle(idle, reply)
    }

    fn cut(&self) {
        self.socket().shut(Shutdown::Both);
    }
}

#[derive(Clone)]
pub struct PlainLink {
    socket: Arc<Socket>,
}

impl PlainLink {
    #[must_use]
    pub fn over(stream: TcpStream) -> Self {
        Self { socket: Arc::new(Socket::new(stream, SocketWait::Idle(None))) }
    }
}

impl Link for PlainLink {
    fn socket(&self) -> &Socket {
        &self.socket
    }
}

impl Read for PlainLink {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.socket.arriving(buf)
    }
}

impl Write for PlainLink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.socket.say(buf).map(|()| buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

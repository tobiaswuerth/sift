use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rustls::{ClientConnection, Connection as Records, ServerConnection};
use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};

use crate::identity::Presented;
use crate::mistrust::Mistrust;
use crate::trust::{Trusted, broken, mistrusted, server_name};

pub const MOST_ARRIVED: usize = 16 << 10;
const CUT_NOTICED: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub struct Hurry {
    pub clock: Arc<dyn Clock>,
    pub deadline: Deadline,
}

impl Hurry {
    fn left(&self) -> io::Result<Option<Duration>> {
        let left = self.deadline.left(self.clock.as_ref());
        if left.is_zero() { Err(ErrorKind::TimedOut.into()) } else { Ok(Some(left)) }
    }
}

fn timely(error: io::Error) -> io::Error {
    if error.kind() == ErrorKind::WouldBlock { ErrorKind::TimedOut.into() } else { error }
}

struct Hurried<'a> {
    stream: &'a TcpStream,
    hurry: &'a Hurry,
}

impl Read for Hurried<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(self.hurry.left()?)?;
        self.stream.read(buf).map_err(timely)
    }
}

impl Write for Hurried<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(self.hurry.left()?)?;
        self.stream.write(buf).map_err(timely)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Sealing {
    records: Records,
    arrived: Vec<u8>,
}

impl Sealing {
    fn opened(&mut self, into: &mut [u8]) -> io::Result<Option<usize>> {
        loop {
            match self.records.reader().read(into) {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                read => return read.map(Some),
            }
            if self.arrived.is_empty() {
                return Ok(None);
            }
            let mut rest = self.arrived.as_slice();
            let taken = self.records.read_tls(&mut rest)?;
            self.arrived.drain(..taken);
            self.records.process_new_packets().map_err(io::Error::other)?;
        }
    }

    fn sealed(&mut self, bytes: &[u8], into: &mut Vec<u8>) -> io::Result<usize> {
        let taken = self.records.writer().write(bytes)?;
        while self.records.wants_write() {
            self.records.write_tls(into)?;
        }
        Ok(taken)
    }
}

enum SocketWait {
    Hurried(Hurry),
    Idle(Option<Duration>),
}

struct Duplex {
    stream: TcpStream,
    sealing: Mutex<Sealing>,
    sending: Mutex<()>,
    receiving: Mutex<()>,
    waiting: Mutex<SocketWait>,
}

impl Duplex {
    fn most(&self) -> io::Result<Option<Duration>> {
        match &*locked(&self.waiting) {
            SocketWait::Hurried(hurry) => hurry.left(),
            SocketWait::Idle(most) => Ok(*most),
        }
    }

    fn arriving(&self, into: &mut [u8]) -> io::Result<usize> {
        let mut stream = &self.stream;
        let mut left = self.most()?.unwrap_or(Duration::MAX);
        loop {
            let look = left.min(CUT_NOTICED);
            if look.is_zero() {
                return Err(ErrorKind::TimedOut.into());
            }
            stream.set_read_timeout(Some(look))?;
            match stream.peek(&mut [0]).map_err(timely) {
                Err(error) if error.kind() == ErrorKind::TimedOut => {
                    left = left.saturating_sub(look).min(self.most()?.unwrap_or(Duration::MAX));
                }
                arrived => return arrived.and_then(|_waiting| stream.read(into)).map_err(timely),
            }
        }
    }
}

#[derive(Clone)]
pub struct TlsLink {
    duplex: Arc<Duplex>,
}

impl TlsLink {
    pub fn joined(stream: TcpStream, trusted: &Trusted, address: &str, hurry: Hurry) -> Result<Self, Mistrust> {
        let named = server_name(address)?;
        let client = ClientConnection::new(trusted.config(), named).map_err(|error| mistrusted(&error))?;
        Self::greeted(stream, client.into(), hurry)
    }

    pub fn received(stream: TcpStream, presented: &Presented, hurry: Hurry) -> Result<Self, Mistrust> {
        let server = ServerConnection::new(presented.config()).map_err(|error| mistrusted(&error))?;
        Self::greeted(stream, server.into(), hurry)
    }

    fn greeted(stream: TcpStream, mut records: Records, hurry: Hurry) -> Result<Self, Mistrust> {
        records.complete_io(&mut Hurried { stream: &stream, hurry: &hurry }).map_err(|error| broken(&error))?;
        let sealing = Mutex::new(Sealing { records, arrived: Vec::new() });
        let (sending, receiving, waiting) =
            (Mutex::default(), Mutex::default(), Mutex::new(SocketWait::Hurried(hurry)));
        Ok(Self { duplex: Arc::new(Duplex { stream, sealing, sending, receiving, waiting }) })
    }

    pub fn settle(&self, idle: Option<Duration>, reply: Option<Duration>) -> io::Result<()> {
        *locked(&self.duplex.waiting) = SocketWait::Idle(idle);
        self.duplex.stream.set_write_timeout(reply)
    }

    pub fn cut(&self) {
        self.duplex.stream.shutdown(Shutdown::Both).unwrap_or_default();
    }
}

impl Read for TlsLink {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut piece = [0_u8; MOST_ARRIVED];
        let _turn = locked(&self.duplex.receiving);
        loop {
            let opened = locked(&self.duplex.sealing).opened(buf)?;
            if let Some(opened) = opened {
                return Ok(opened);
            }
            let arrived = self.duplex.arriving(&mut piece)?;
            if arrived == 0 {
                return Ok(0);
            }
            locked(&self.duplex.sealing).arrived.extend_from_slice(piece.get(..arrived).unwrap_or_default());
        }
    }
}

impl Write for TlsLink {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _turn = locked(&self.duplex.sending);
        let mut records = Vec::new();
        let taken = locked(&self.duplex.sealing).sealed(buf, &mut records)?;
        let mut stream = &self.duplex.stream;
        stream.write_all(&records).map_err(timely).inspect_err(|_cut_short| {
            stream.shutdown(Shutdown::Write).unwrap_or_default();
        })?;
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

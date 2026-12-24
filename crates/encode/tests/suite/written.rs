use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};

use sift_core::held::{awaited, locked};
use sift_proto::message::{Message, VERSION};
use sift_proto::reading::PageMessage;
use sift_proto::stream::{receive, send};

use crate::{PATIENCE, TOKEN};

#[derive(Default)]
struct Record {
    batches: Vec<Vec<Message>>,
    held: bool,
    open: bool,
}

pub(crate) struct Written {
    record: Mutex<Record>,
    changed: Condvar,
    holding: usize,
}

impl Written {
    pub(crate) fn holding(batch: usize) -> Arc<Self> {
        Arc::new(Self { record: Mutex::default(), changed: Condvar::new(), holding: batch })
    }

    fn note(&self, batch: Vec<Message>) {
        locked(&self.record).batches.push(batch);
    }

    fn pause(&self) -> io::Result<()> {
        let mut record = locked(&self.record);
        if record.batches.len() != self.holding {
            return Ok(());
        }
        record.held = true;
        self.changed.notify_all();
        let record = awaited(&self.changed, record, PATIENCE, |record| !record.open);
        if record.open { Ok(()) } else { Err(io::ErrorKind::TimedOut.into()) }
    }

    pub(crate) fn held(&self) -> bool {
        awaited(&self.changed, locked(&self.record), PATIENCE, |record| !record.held).held
    }

    pub(crate) fn release(&self) {
        locked(&self.record).open = true;
        self.changed.notify_all();
    }

    pub(crate) fn calls(&self) -> Vec<Vec<u64>> {
        locked(&self.record).batches.iter().map(|batch| batch.iter().filter_map(called).collect()).collect()
    }
}

const fn called(message: &Message) -> Option<u64> {
    match message {
        Message::Hello { .. } => Some(0),
        Message::Encode { call, .. }
        | Message::Rank { call, .. }
        | Message::Convert { call, .. }
        | Message::Draw { call, .. } => Some(call.id),
        Message::Page(PageMessage::Look { id, .. }) => Some(*id),
        Message::Ready(_)
        | Message::Vectors { .. }
        | Message::Scores { .. }
        | Message::Failed { .. }
        | Message::Refused { .. }
        | Message::Reading { .. }
        | Message::Part { .. }
        | Message::Readouts { .. }
        | Message::Drawn { .. }
        | Message::Undrawn { .. }
        | Message::Page(_)
        | Message::Bye => None,
    }
}

pub(crate) struct Recorder {
    inner: TcpStream,
    unflushed: Vec<u8>,
    written: Arc<Written>,
}

impl Recorder {
    pub(crate) fn new(inner: TcpStream, written: &Arc<Written>) -> Self {
        Self { inner, unflushed: Vec::new(), written: Arc::clone(written) }
    }
}

impl Write for Recorder {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.unflushed.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let mut rest = self.unflushed.as_slice();
        let mut batch = Vec::new();
        while let Some(message) = receive(&mut rest)? {
            batch.push(message);
        }
        self.written.note(batch);
        self.inner.write_all(&self.unflushed)?;
        self.unflushed.clear();
        self.written.pause()
    }
}

pub(crate) struct Cut {
    inner: TcpStream,
    left: usize,
    kind: io::ErrorKind,
    said: &'static str,
}

impl Cut {
    pub(crate) fn after_greeting(inner: TcpStream, kind: io::ErrorKind, said: &'static str) -> io::Result<Self> {
        let mut greeting = Vec::new();
        send(&mut greeting, &Message::Hello { version: VERSION, token: TOKEN.to_owned(), allowance: None })?;
        Ok(Self { inner, left: greeting.len(), kind, said })
    }
}

impl Write for Cut {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Err(io::Error::new(self.kind, self.said));
        }
        let taken = self.inner.write(buf.get(..self.left).unwrap_or(buf))?;
        self.left = self.left.saturating_sub(taken);
        Ok(taken)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

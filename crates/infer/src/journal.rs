use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};

pub const LINES_A_SPAN: u32 = 20;
pub const LINE_SPAN: Duration = Duration::from_mins(1);

pub type WorkerLog = Arc<Mutex<Box<dyn Write + Send>>>;

struct Logged {
    log: WorkerLog,
}

impl Write for Logged {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        locked(&self.log).write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        locked(&self.log).flush()
    }
}

#[derive(Default)]
struct LineRate {
    since: Moment,
    said: u32,
    left_out: u64,
}

impl LineRate {
    fn admit(&mut self, now: Moment) -> Option<u64> {
        if now.since(self.since) >= LINE_SPAN {
            (self.since, self.said) = (now, 0);
        }
        if self.said >= LINES_A_SPAN {
            self.left_out = self.left_out.saturating_add(1);
            return None;
        }
        self.said = self.said.saturating_add(1);
        Some(std::mem::take(&mut self.left_out))
    }
}

#[derive(Clone)]
pub struct Journal {
    log: WorkerLog,
    clock: Arc<dyn Clock>,
    callers: Arc<Mutex<LineRate>>,
    runs: Arc<Mutex<LineRate>>,
}

impl Journal {
    #[must_use]
    pub fn new(log: WorkerLog, clock: Arc<dyn Clock>) -> Self {
        Self { log, clock, callers: Arc::default(), runs: Arc::default() }
    }

    pub(crate) fn writer(&self) -> impl Write + Send + use<> {
        Logged { log: Arc::clone(&self.log) }
    }

    pub(crate) fn note(&self, said: &str) -> io::Result<()> {
        writeln!(locked(&self.log), "sift-model: {said}")
    }

    pub(crate) fn note_caller(&self, said: &str) {
        self.note_within(&self.callers, said);
    }

    pub(crate) fn note_run(&self, said: &str) {
        self.note_within(&self.runs, said);
    }

    fn note_within(&self, rate: &Mutex<LineRate>, said: &str) {
        let admitted = locked(rate).admit(self.clock.now());
        let noted = match admitted {
            None => Ok(()),
            Some(0) => self.note(said),
            Some(more) => self.note(&format!("{said} ({more} lines like it were left out before)")),
        };
        drop(noted);
    }
}

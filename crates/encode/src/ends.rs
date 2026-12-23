use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::{Child, ExitStatus};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked, waited};
use sift_sched::pool::Spawn;

use crate::fault::WorkerFault;
use crate::link::{Link, SILENT, WorkerPatience};

const LEAVING: Duration = Duration::from_secs(5);
const CHILD_NAP: Duration = Duration::from_millis(10);
const CHILD_TRIES: usize = 500;

#[derive(Default)]
struct WriterDone {
    done: Mutex<bool>,
    changed: Condvar,
}

impl WriterDone {
    fn finish(&self) {
        *locked(&self.done) = true;
        self.changed.notify_all();
    }

    fn await_end(&self, most: Duration) {
        let waiting = awaited(&self.changed, locked(&self.done), most, |done| !*done);
        drop(waiting);
    }
}

pub trait Attended: Send {
    fn kill(&mut self) -> std::io::Result<()>;

    fn ended(&mut self) -> std::io::Result<Option<ExitStatus>>;
}

impl Attended for Child {
    fn kill(&mut self) -> std::io::Result<()> {
        Self::kill(self)
    }

    fn ended(&mut self) -> std::io::Result<Option<ExitStatus>> {
        self.try_wait()
    }
}

type WorkerProcess = Arc<Mutex<Option<Box<dyn Attended>>>>;

pub(crate) struct Ends {
    pub(crate) link: Arc<Link>,
    writer: Arc<WriterDone>,
    child: WorkerProcess,
    socket: Option<Arc<TcpStream>>,
}

pub struct Wires {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn Read + Send>,
}

#[derive(Default)]
pub(crate) struct Behind {
    pub(crate) child: Option<Box<dyn Attended>>,
    pub(crate) socket: Option<Arc<TcpStream>>,
}

pub(crate) struct LinkStream {
    pub(crate) stream: Arc<TcpStream>,
}

impl Read for LinkStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut stream = self.stream.as_ref();
        stream.read(buf)
    }
}

impl Write for LinkStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut stream = self.stream.as_ref();
        stream.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let mut stream = self.stream.as_ref();
        stream.flush()
    }
}

impl Ends {
    pub(crate) fn open(
        wires: Wires,
        behind: Behind,
        patience: WorkerPatience,
        spawn: Spawn<'_>,
    ) -> Result<Self, WorkerFault> {
        let Wires { mut to, mut from } = wires;
        let Behind { child, socket } = behind;
        let link = Arc::new(Link::new(patience));
        let ended = Arc::new(WriterDone::default());
        let ends =
            Self { link: Arc::clone(&link), writer: Arc::clone(&ended), child: Arc::new(Mutex::new(child)), socket };
        let writing = Arc::clone(&link);
        let finished = Arc::clone(&ended);
        let runs = move || {
            writing.write(&mut to);
            finished.finish();
        };
        if let Err(error) = spawn("sift-model-calls".to_owned(), Box::new(runs)) {
            let fault = unstarted(&error);
            ended.finish();
            ends.link.end(fault.to_string());
            ends.part();
            return Err(fault);
        }
        let answering = Arc::clone(&link);
        let leaving = Arc::clone(&ends.child);
        let answers = move || {
            answering.read(&mut from);
            kill(&leaving);
            await_death(&leaving);
        };
        if let Err(error) = spawn("sift-model-answers".to_owned(), Box::new(answers)) {
            let fault = unstarted(&error);
            ends.link.end(fault.to_string());
            ends.part();
            return Err(fault);
        }
        Ok(ends)
    }

    pub(crate) fn cut(&self) {
        kill(&self.child);
        self.socket.iter().for_each(|socket| socket.shutdown(Shutdown::Both).unwrap_or_default());
    }

    fn part(&self) {
        if locked(&self.child).is_some() {
            self.link.await_end(LEAVING);
        }
        self.cut();
        await_death(&self.child);
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        if self.link.broken().is_some() {
            return self.cut();
        }
        if locked(&self.child).is_some() || self.socket.is_none() {
            self.link.close();
            self.writer.await_end(LEAVING);
        }
        self.part();
        self.link.end(SILENT.to_owned());
        self.writer.await_end(LEAVING);
    }
}

fn kill(child: &WorkerProcess) {
    locked(child).iter_mut().for_each(|child| child.kill().unwrap_or_default());
}

fn await_death(child: &WorkerProcess) {
    for _ in 0..CHILD_TRIES {
        if locked(child).as_mut().is_none_or(|child| child.ended().is_ok_and(|status| status.is_some())) {
            return;
        }
        nap(CHILD_NAP);
    }
}

fn nap(most: Duration) {
    let held = Mutex::new(());
    let changed = Condvar::new();
    let waiting = waited(&changed, locked(&held), most);
    drop(waiting);
}

fn unstarted(error: &std::io::Error) -> WorkerFault {
    WorkerFault::Unreachable(format!("no thread could be started: {error}"))
}

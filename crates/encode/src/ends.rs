use std::io::{Read, Write};
use std::process::{Child, ExitStatus};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked, nap};
use sift_proto::ending::{STUCK_EXIT, UNLOADED_EXIT};
use sift_sched::pool::Spawn;
use sift_tls::duplex::TlsLink;

use crate::fault::WorkerFault;
use crate::link::{Link, SILENT, WorkerPatience};

const LEAVING: Duration = Duration::from_secs(5);
const CHILD_NAP: Duration = Duration::from_millis(10);
const CHILD_TRIES: usize = 500;
const PARTING_TRIES: usize = 50;
const LEFT_ALONE: &str = "the model worker ended itself, since its caller was gone or a run of the model was stuck: ask \
                        again, which starts it anew";
const LOADED_LATE: &str = "the model worker ended itself, since the model was not loaded in time: free the memory and the \
                        processor of the machine, or choose a smaller model";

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
    remote: Option<TlsLink>,
}

pub struct Wires {
    pub to: Box<dyn Write + Send>,
    pub from: Box<dyn Read + Send>,
}

#[derive(Default)]
pub(crate) struct Behind {
    pub(crate) child: Option<Box<dyn Attended>>,
    pub(crate) remote: Option<TlsLink>,
}

impl Ends {
    pub(crate) fn open(
        wires: Wires,
        behind: Behind,
        patience: WorkerPatience,
        spawn: Spawn<'_>,
    ) -> Result<Self, WorkerFault> {
        let Wires { mut to, mut from } = wires;
        let Behind { child, remote } = behind;
        let link = Arc::new(Link::new(patience));
        let ended = Arc::new(WriterDone::default());
        let ends =
            Self { link: Arc::clone(&link), writer: Arc::clone(&ended), child: Arc::new(Mutex::new(child)), remote };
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
        let (leaving, distant) = (Arc::clone(&ends.child), ends.remote.clone());
        let answers = move || {
            answering.read(&mut from, &|| parting(&leaving));
            distant.iter().for_each(TlsLink::cut);
            kill(&leaving);
            await_death(&leaving, CHILD_TRIES);
        };
        if let Err(error) = spawn("sift-model-answers".to_owned(), Box::new(answers)) {
            let fault = unstarted(&error);
            ends.link.end(fault.to_string());
            ends.part();
            return Err(fault);
        }
        Ok(ends)
    }

    pub(crate) fn expect_signs(&self, silent: Duration, reply: Duration) -> std::io::Result<()> {
        self.remote.iter().try_for_each(|link| link.settle(Some(silent), Some(reply)))
    }

    pub(crate) fn cut(&self) {
        kill(&self.child);
        self.remote.iter().for_each(TlsLink::cut);
    }

    fn part(&self) {
        if locked(&self.child).is_some() {
            self.link.await_end(LEAVING);
        }
        self.cut();
        await_death(&self.child, CHILD_TRIES);
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        if self.link.broken().is_some() {
            return self.cut();
        }
        if self.remote.is_none() {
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

fn await_death(child: &WorkerProcess, tries: usize) {
    for _ in 0..tries {
        if locked(child).as_mut().is_none_or(|child| child.ended().is_ok_and(|status| status.is_some())) {
            return;
        }
        nap(CHILD_NAP);
    }
}

fn parting(child: &WorkerProcess) -> Option<String> {
    await_death(child, PARTING_TRIES);
    let ended = locked(child).as_mut()?.ended();
    let code = match ended {
        Ok(status) => status?.code()?,
        Err(error) => return Some(format!("the model worker ended, and the system does not say how: {error}")),
    };
    let known = [(STUCK_EXIT, LEFT_ALONE), (UNLOADED_EXIT, LOADED_LATE)];
    known.into_iter().find(|(own, _)| i32::from(*own) == code).map(|(_, said)| said.to_owned())
}

fn unstarted(error: &std::io::Error) -> WorkerFault {
    WorkerFault::Unreachable(format!("no thread could be started: {error}"))
}

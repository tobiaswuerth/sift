use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Child;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::Duration;

use crate::fault::ConvertFault;
use crate::kind;
use crate::role::{Converter, ConverterKind};
use sift_core::held::locked;
use sift_core::text::told;
use sift_core::time::spanned;
use sift_proto::message::{Message, Sent, Ticket};
use sift_proto::readout::Readout;
use sift_proto::stream::{receive, send};
use sift_sched::pool::{Spawn, Task, spawned};

const CONVERT_SILENT: &str = "the convert worker ended without an answer: run it by hand to see why";
const CONVERT_UNASKED: &str = "the convert worker answered a call it was not asked: run the same sift on both ends";
const CONVERT_ODD: &str = "the convert worker answered something else than blocks";
const STOP_NAP: Duration = Duration::from_millis(10);
const STOP_TRIES: usize = 500;
pub const ANSWER_QUEUE: usize = 16;

enum Intake {
    Message(Message),
    Closed(String),
}

struct Conversation {
    to: Box<dyn Write + Send>,
    answers: Receiver<Intake>,
    broken: Option<String>,
}

pub struct Process {
    session: Mutex<Conversation>,
    child: Mutex<Option<Child>>,
    patience: Duration,
    calls: AtomicU64,
}

impl Process {
    pub fn start(program: &Path, patience: Duration, cap: Option<u64>) -> Result<Self, ConvertFault> {
        Self::started_with(program, patience, cap, &spawn_default)
    }

    pub fn started_with(
        program: &Path,
        patience: Duration,
        cap: Option<u64>,
        spawn: Spawn<'_>,
    ) -> Result<Self, ConvertFault> {
        let arguments: Vec<OsString> = Vec::new();
        let mut child = sift_start::spawn(program, &arguments, cap)
            .map_err(|error| unable(&program.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let Some((to, from)) = pipes else { return Err(ConvertFault::Ended(CONVERT_SILENT.to_owned())) };
        Self::open(Box::new(to), Box::new(from), Some(child), patience, spawn)
    }

    pub fn paired(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        patience: Duration,
    ) -> Result<Self, ConvertFault> {
        Self::paired_with(to, from, patience, &spawn_default)
    }

    pub fn paired_with(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        patience: Duration,
        spawn: Spawn<'_>,
    ) -> Result<Self, ConvertFault> {
        Self::open(to, from, None, patience, spawn)
    }

    fn open(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        child: Option<Child>,
        patience: Duration,
        spawn: Spawn<'_>,
    ) -> Result<Self, ConvertFault> {
        let (sender, answers) = sync_channel(ANSWER_QUEUE);
        let runs = move || read_answers(from, &sender);
        let mut child = child;
        if let Err(error) = spawn("sift-convert-answers".to_owned(), Box::new(runs)) {
            if let Some(mut process) = child.take() {
                stop(&mut process);
            }
            return Err(unstarted(&error));
        }
        let session = Conversation { to, answers, broken: None };
        Ok(Self { session: Mutex::new(session), child: Mutex::new(child), patience, calls: AtomicU64::new(1) })
    }

    fn asked(&self, name: &str, sent: Sent) -> Result<Vec<Readout>, ConvertFault> {
        let mut session = locked(&self.session);
        if let Some(reason) = &session.broken {
            return Err(ConvertFault::Ended(reason.clone()));
        }
        let id = self.calls.fetch_add(1, Ordering::Relaxed);
        let budget_ms = u32::try_from(self.patience.as_millis()).unwrap_or(u32::MAX);
        let call = Ticket { id, urgent: false, budget_ms };
        let message = Message::Convert { call, name: name.to_owned(), sent };
        if let Err(error) = send(&mut *session.to, &message) {
            let reason = format!("the convert worker could not be told: {}", told(error));
            return Err(failed(&mut session, reason));
        }
        let reply = session.answers.recv_timeout(self.patience);
        settled(self, &mut session, id, reply)
    }
}

impl Converter for Process {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        kind::kind(name)
    }

    fn broken(&self) -> Option<ConvertFault> {
        locked(&self.session).broken.clone().map(ConvertFault::Ended)
    }

    fn convert(&self, name: &str, bytes: Vec<u8>) -> Result<Vec<Readout>, ConvertFault> {
        self.asked(name, Sent::Bytes(bytes))
    }

    fn convert_file(&self, name: &str, file: &Path, size: u64) -> Result<Vec<Readout>, ConvertFault> {
        self.asked(name, Sent::Path { path: file.to_string_lossy().into_owned(), size })
    }
}

fn failed(session: &mut Conversation, reason: String) -> ConvertFault {
    session.broken = Some(reason.clone());
    ConvertFault::Ended(reason)
}

fn settled(
    process: &Process,
    session: &mut Conversation,
    id: u64,
    reply: Result<Intake, RecvTimeoutError>,
) -> Result<Vec<Readout>, ConvertFault> {
    match reply {
        Ok(Intake::Message(Message::Readouts { id: got, readouts })) if got == id => Ok(readouts),
        Ok(Intake::Message(Message::Failed { id: got, reason })) if got == id => Err(ConvertFault::Refused(reason)),
        Ok(Intake::Message(Message::Failed { id: 0, reason }) | Intake::Closed(reason)) => Err(failed(session, reason)),
        Ok(Intake::Message(Message::Readouts { .. } | Message::Failed { .. })) => {
            Err(failed(session, CONVERT_UNASKED.to_owned()))
        }
        Ok(Intake::Message(_)) => Err(failed(session, CONVERT_ODD.to_owned())),
        Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
            let reason = format!("the convert worker did not answer within {}: it is ended", spanned(process.patience));
            Err(failed(session, reason))
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let child = locked(&self.child).take();
        let Some(mut child) = child else { return };
        leave(self);
        stop(&mut child);
    }
}

fn leave(process: &Process) {
    let mut session = locked(&process.session);
    let sent = send(&mut *session.to, &Message::Bye);
    drop(sent);
}

fn read_answers(mut from: Box<dyn Read + Send>, sender: &SyncSender<Intake>) {
    loop {
        let reply = match receive(&mut from) {
            Ok(Some(message)) => Intake::Message(message),
            Ok(None) => Intake::Closed(CONVERT_SILENT.to_owned()),
            Err(error) => Intake::Closed(told(error)),
        };
        let ended = matches!(reply, Intake::Closed(_));
        if sender.send(reply).is_err() {
            return;
        }
        if ended {
            return;
        }
    }
}

fn spawn_default(name: String, work: Task) -> std::io::Result<()> {
    let running = spawned(&name, work)?;
    drop(name);
    drop(running);
    Ok(())
}

fn stop(child: &mut Child) {
    child.kill().unwrap_or_default();
    for _ in 0..STOP_TRIES {
        if child.try_wait().is_ok_and(|done| done.is_some()) {
            return;
        }
        nap(STOP_NAP);
    }
}

fn nap(most: Duration) {
    let held = Mutex::new(());
    let changed = std::sync::Condvar::new();
    let waiting = sift_core::held::awaited(&changed, locked(&held), most, |()| true);
    drop(waiting);
}

fn unstarted(error: &std::io::Error) -> ConvertFault {
    ConvertFault::Unreachable(format!("no thread could be started: {error}"))
}

fn unable(named: &str, error: impl std::fmt::Display) -> ConvertFault {
    ConvertFault::Unreachable(format!("the convert worker {named} could not be reached: {error}"))
}

use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::fault::ConvertFault;
use crate::kind;
use crate::role::{Allotment, Converter, ConverterKind};
use sift_core::held::{locked, nap};
use sift_core::text::told;
use sift_core::time::{Clock, Deadline};
use sift_proto::message::{Message, Sent, SkippedFile, Ticket};
use sift_proto::readout::Readout;
use sift_proto::stream::{receive, send};
use sift_sched::pool::{Spawn, detach};

const CONVERT_SILENT: &str = "the convert worker ended without an answer: run it by hand to see why";
const CONVERT_UNASKED: &str = "the convert worker answered a call it was not asked: run the same sift on both ends";
const CONVERT_ODD: &str = "the convert worker answered something else than blocks";
const MOST_PATIENCES: u32 = 10;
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

struct WorkTerms {
    allotment: Allotment,
    clock: Arc<dyn Clock>,
}

pub struct Process {
    session: Mutex<Conversation>,
    child: Mutex<Option<Child>>,
    terms: WorkTerms,
    calls: AtomicU64,
}

impl Process {
    pub fn start(
        program: &Path,
        patience: Duration,
        cap: Option<u64>,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, ConvertFault> {
        Self::started_with(program, patience, cap, clock, &detach)
    }

    pub fn started_with(
        program: &Path,
        patience: Duration,
        cap: Option<u64>,
        clock: Arc<dyn Clock>,
        spawn: Spawn<'_>,
    ) -> Result<Self, ConvertFault> {
        let arguments: Vec<OsString> = Vec::new();
        let mut child = sift_start::spawn(program, &arguments, cap)
            .map_err(|error| unable(&program.display().to_string(), &error))?;
        let pipes = child.stdin.take().zip(child.stdout.take());
        let Some((to, from)) = pipes else { return Err(ConvertFault::Ended(CONVERT_SILENT.to_owned())) };
        let allotment = Allotment { memory: cap.unwrap_or(u64::MAX), patience };
        Self::open(Box::new(to), Box::new(from), Some(child), WorkTerms { allotment, clock }, spawn)
    }

    pub fn paired(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        patience: Duration,
        clock: Arc<dyn Clock>,
    ) -> Result<Self, ConvertFault> {
        Self::paired_with(to, from, patience, clock, &detach)
    }

    pub fn paired_with(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        patience: Duration,
        clock: Arc<dyn Clock>,
        spawn: Spawn<'_>,
    ) -> Result<Self, ConvertFault> {
        let allotment = Allotment { memory: u64::MAX, patience };
        Self::open(to, from, None, WorkTerms { allotment, clock }, spawn)
    }

    fn open(
        to: Box<dyn Write + Send>,
        from: Box<dyn Read + Send>,
        child: Option<Child>,
        terms: WorkTerms,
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
        Ok(Self { session: Mutex::new(session), child: Mutex::new(child), terms, calls: AtomicU64::new(1) })
    }
}

fn asked(process: &Process, name: &str, sent: Sent, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
    let mut session = locked(&process.session);
    if let Some(reason) = &session.broken {
        return Err(ConvertFault::Untaken(reason.clone()));
    }
    let id = process.calls.fetch_add(1, Ordering::Relaxed);
    let budget_ms = u32::try_from(process.terms.allotment.patience.as_millis()).unwrap_or(u32::MAX);
    let call = Ticket { id, urgent: false, budget_ms };
    let message = Message::Convert { call, name: name.to_owned(), sent, skipped: skipped.to_vec() };
    if let Err(error) = send(&mut *session.to, &message) {
        let reason = format!("the convert worker could not be told: {}", told(error));
        return Err(failed(&mut session, reason));
    }
    awaited(&process.terms, &mut session, id, skipped.len())
}

fn awaited(
    terms: &WorkTerms,
    session: &mut Conversation,
    id: u64,
    others: usize,
) -> Result<Vec<Readout>, ConvertFault> {
    let (clock, patience) = (terms.clock.as_ref(), terms.allotment.patience);
    let most = patience.saturating_mul(MOST_PATIENCES);
    let whole = Deadline::within(clock, most);
    let mut at = String::new();
    while !whole.passed(clock) {
        let left = whole.left(clock);
        match session.answers.recv_timeout(patience.min(left)) {
            Ok(Intake::Message(Message::Reading { id: got, path })) if got == id => at = path,
            Ok(reply) => return settled(session, id, reply).map_err(|fault| fault.inside(at, others)),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) if left < patience => break,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return Err(late(session, patience).inside(at, others));
            }
        }
    }
    Err(late(session, most))
}

impl Converter for Process {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        kind::kind(name)
    }

    fn allotment(&self) -> Allotment {
        self.terms.allotment
    }

    fn broken(&self) -> Option<ConvertFault> {
        locked(&self.session).broken.clone().map(ConvertFault::Ended)
    }

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        asked(self, name, Sent::Bytes(bytes), skipped)
    }

    fn convert_file(
        &self,
        name: &str,
        file: &Path,
        size: u64,
        skipped: &[SkippedFile],
    ) -> Result<Vec<Readout>, ConvertFault> {
        asked(self, name, Sent::Path { path: file.to_string_lossy().into_owned(), size }, skipped)
    }
}

fn failed(session: &mut Conversation, reason: String) -> ConvertFault {
    session.broken = Some(reason.clone());
    ConvertFault::Ended(reason)
}

fn late(session: &mut Conversation, waited: Duration) -> ConvertFault {
    let late = ConvertFault::Late(waited);
    session.broken = Some(late.to_string());
    late
}

fn settled(session: &mut Conversation, id: u64, reply: Intake) -> Result<Vec<Readout>, ConvertFault> {
    match reply {
        Intake::Message(Message::Readouts { id: got, readouts }) if got == id => Ok(readouts),
        Intake::Message(Message::Failed { id: got, reason }) if got == id => Err(ConvertFault::Refused(reason)),
        Intake::Message(Message::Failed { id: 0, reason }) | Intake::Closed(reason) => Err(failed(session, reason)),
        Intake::Message(Message::Readouts { .. } | Message::Failed { .. } | Message::Reading { .. }) => {
            Err(failed(session, CONVERT_UNASKED.to_owned()))
        }
        Intake::Message(_) => Err(failed(session, CONVERT_ODD.to_owned())),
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

fn stop(child: &mut Child) {
    child.kill().unwrap_or_default();
    for _ in 0..STOP_TRIES {
        if child.try_wait().is_ok_and(|done| done.is_some()) {
            return;
        }
        nap(STOP_NAP);
    }
}

fn unstarted(error: &std::io::Error) -> ConvertFault {
    ConvertFault::Unreachable(format!("no thread could be started: {error}"))
}

fn unable(named: &str, error: impl std::fmt::Display) -> ConvertFault {
    ConvertFault::Unreachable(format!("the convert worker {named} could not be reached: {error}"))
}

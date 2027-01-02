use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::Path;
use std::process::Child;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use crate::drawing::GivePage;
use crate::fault::ConvertFault;
use crate::kind;
use crate::role::{Allotment, Converter, ConverterKind, PageDrawer, TurnEnd};
use crate::unfolding::{CONVERT_ODD, Unfolding, finish};
use sift_core::held::{locked, nap};
use sift_core::text::told;
use sift_core::time::{Clock, Deadline};
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::page::{DrawnPage, PagesWanted};
use sift_proto::readout::Readout;
use sift_proto::stream::{receive, send};
use sift_sched::pool::{Spawn, detach};

const CONVERT_SILENT: &str = "the convert worker ended without an answer: run it by hand to see why";
const CONVERT_UNASKED: &str = "the convert worker answered a call it was not asked: run the same sift on both ends";
const TURN_OVER: &str = "the convert worker is ended: the turn of the file it read is over";
const PAGE_UNASKED: &str = "the convert worker answered a page out of turn: run the same sift on both ends";
const PAGE_ODD: &str = "the convert worker answered something else than pages: run the same sift on both ends";
const PAGES_UNWANTED: &str = "the convert worker is ended: the pages it draws are wanted no more";
pub const TURN_PATIENCES: u32 = 10;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Departure {
    Left,
    Stopped,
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
        opened(Box::new(to), Box::new(from), Some(child), WorkTerms { allotment, clock }, spawn)
    }

    pub fn close(&self) -> Option<Departure> {
        let mut child = locked(&self.child).take()?;
        leave(self);
        if locked(&self.session).broken.is_none() {
            await_exit(&mut child);
        }
        stop(&mut child);
        let left = child.try_wait().is_ok_and(|ended| ended.is_some_and(|status| status.success()));
        Some(if left { Departure::Left } else { Departure::Stopped })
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
        opened(to, from, None, WorkTerms { allotment, clock }, spawn)
    }
}

fn opened(
    to: Box<dyn Write + Send>,
    from: Box<dyn Read + Send>,
    child: Option<Child>,
    terms: WorkTerms,
    spawn: Spawn<'_>,
) -> Result<Process, ConvertFault> {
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
    Ok(Process { session: Mutex::new(session), child: Mutex::new(child), terms, calls: AtomicU64::new(1) })
}

fn asked(process: &Process, name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
    let (name, terms) = (name.to_owned(), unfolding.terms().clone());
    let CallBegun { mut session, id } =
        begin(process, |call| Message::Convert { call, name, sent: sent.clone(), terms })?;
    awaited(&process.terms, &mut session, id, unfolding)
}

struct CallBegun<'a> {
    session: MutexGuard<'a, Conversation>,
    id: u64,
}

fn begin(process: &Process, message: impl FnOnce(Ticket) -> Message) -> Result<CallBegun<'_>, ConvertFault> {
    let mut session = locked(&process.session);
    if let Some(reason) = &session.broken {
        return Err(ConvertFault::Untaken(reason.clone()));
    }
    let id = process.calls.fetch_add(1, Ordering::Relaxed);
    let budget_ms = u32::try_from(process.terms.allotment.patience.as_millis()).unwrap_or(u32::MAX);
    if let Err(error) = send(&mut *session.to, &message(Ticket { id, urgent: false, budget_ms })) {
        let reason = format!("the convert worker could not be told: {}", told(error));
        return Err(failed(&mut session, reason));
    }
    Ok(CallBegun { session, id })
}

fn awaited(
    terms: &WorkTerms,
    session: &mut Conversation,
    id: u64,
    unfolding: &mut Unfolding,
) -> Result<TurnEnd, ConvertFault> {
    let (clock, patience) = (terms.clock.as_ref(), terms.allotment.patience);
    let turn = patience.saturating_mul(TURN_PATIENCES);
    let ends = unfolding.begin(clock, turn);
    loop {
        let reply = match session.answers.recv_timeout(patience) {
            Ok(reply) => reply,
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {
                return Err(unfolding.stopped(late(session, patience)));
            }
        };
        match reply {
            Intake::Message(Message::Part { id: got, place, readout }) if got == id => {
                unfolding.hold(place, readout).inspect_err(|fault| session.broken = Some(fault.to_string()))?;
            }
            Intake::Message(Message::Reading { id: got, path, place }) if got == id => {
                if unfolding.enters(path, place) && ends.passed(clock) {
                    return over(session, unfolding, turn);
                }
            }
            reply @ (Intake::Message(_) | Intake::Closed(_)) => {
                finish(unfolding, settled(session, id, reply).map_err(|fault| unfolding.stopped(fault))?)?;
                return Ok(TurnEnd::Read);
            }
        }
    }
}

fn over(session: &mut Conversation, unfolding: &mut Unfolding, turn: Duration) -> Result<TurnEnd, ConvertFault> {
    if !unfolding.pauses() {
        return Err(unfolding.stopped(late(session, turn)));
    }
    session.broken = Some(TURN_OVER.to_owned());
    Ok(TurnEnd::Paused)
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

    fn convert(&self, name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        asked(self, name, sent, unfolding)
    }
}

impl PageDrawer for Process {
    fn draw(&self, name: &str, sent: &Sent, wanted: &PagesWanted, give: &mut GivePage<'_>) -> Result<(), ConvertFault> {
        let (name, asked) = (name.to_owned(), wanted.clone());
        let CallBegun { mut session, id } =
            begin(self, |call| Message::Draw { call, name, sent: sent.clone(), wanted: asked })?;
        let turn = self.terms.allotment.patience.saturating_mul(TURN_PATIENCES);
        let ends = Deadline::within(self.terms.clock.as_ref(), turn);
        for view in &wanted.pages {
            let due = PageAsked { id, number: view.page, part: view.part };
            let reply = heard(&self.terms, &mut session, id, ends)?;
            let page = page(&mut session, due, reply)?;
            if give(view, page).is_break() && wanted.pages.last() != Some(view) {
                return Err(failed(&mut session, PAGES_UNWANTED.to_owned()));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct PageAsked {
    id: u64,
    number: u32,
    part: u32,
}

fn heard(terms: &WorkTerms, session: &mut Conversation, id: u64, ends: Deadline) -> Result<Intake, ConvertFault> {
    let patience = terms.allotment.patience;
    loop {
        match session.answers.recv_timeout(patience) {
            Ok(Intake::Message(Message::Reading { id: got, .. })) if got == id => {
                if ends.passed(terms.clock.as_ref()) {
                    return Err(late(session, patience.saturating_mul(TURN_PATIENCES)));
                }
            }
            Ok(reply) => return Ok(reply),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return Err(late(session, patience)),
        }
    }
}

fn page(
    session: &mut Conversation,
    asked: PageAsked,
    reply: Intake,
) -> Result<Result<DrawnPage, ConvertFault>, ConvertFault> {
    if let Some(fault) = declined(asked.id, &reply) {
        return Err(fault);
    }
    match reply {
        Intake::Message(Message::Drawn { id, page })
            if asked == (PageAsked { id, number: page.number, part: page.part }) =>
        {
            Ok(Ok(page))
        }
        Intake::Message(Message::Undrawn { id, number, part, reason }) if asked == (PageAsked { id, number, part }) => {
            Ok(Err(ConvertFault::Refused(reason)))
        }
        Intake::Message(Message::Failed { id: 0, reason }) | Intake::Closed(reason) => Err(failed(session, reason)),
        Intake::Message(
            Message::Drawn { .. } | Message::Undrawn { .. } | Message::Failed { .. } | Message::Refused { .. },
        ) => Err(failed(session, PAGE_UNASKED.to_owned())),
        Intake::Message(_) => Err(failed(session, PAGE_ODD.to_owned())),
    }
}

fn declined(id: u64, reply: &Intake) -> Option<ConvertFault> {
    match reply {
        Intake::Message(Message::Refused { id: got, reason }) if *got == id => {
            Some(ConvertFault::Refused(reason.clone()))
        }
        Intake::Message(Message::Failed { id: got, reason }) if *got == id => {
            Some(ConvertFault::Changed(reason.clone()))
        }
        Intake::Message(_) | Intake::Closed(_) => None,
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
    if let Some(fault) = declined(id, &reply) {
        return Err(fault);
    }
    match reply {
        Intake::Message(Message::Readouts { id: got, readouts }) if got == id => Ok(readouts),
        Intake::Message(Message::Failed { id: 0, reason }) | Intake::Closed(reason) => Err(failed(session, reason)),
        Intake::Message(
            Message::Readouts { .. }
            | Message::Failed { .. }
            | Message::Refused { .. }
            | Message::Reading { .. }
            | Message::Part { .. },
        ) => Err(failed(session, CONVERT_UNASKED.to_owned())),
        Intake::Message(_) => Err(failed(session, CONVERT_ODD.to_owned())),
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.close();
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
    await_exit(child);
}

fn await_exit(child: &mut Child) {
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

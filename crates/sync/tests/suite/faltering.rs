use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_encode::{Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkOwed, WorkerFault};
use sift_sync::control::CONTROL;
use sift_testkit::encoder::Fake;

pub(crate) enum Falter {
    Sound,
    Unsent(WorkerFault),
    Unanswered(WorkerFault),
}

pub(crate) type Judging = Box<dyn Fn(usize, &[Vec<u32>]) -> Falter + Send + Sync>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SentCall {
    pub(crate) rows: usize,
    pub(crate) accompanied: bool,
    pub(crate) beside: usize,
}

struct StillOut {
    calls: Arc<AtomicUsize>,
}

impl StillOut {
    fn over(calls: &Arc<AtomicUsize>) -> Self {
        calls.fetch_add(1, Ordering::SeqCst);
        Self { calls: Arc::clone(calls) }
    }
}

impl Drop for StillOut {
    fn drop(&mut self) {
        self.calls.fetch_sub(1, Ordering::SeqCst);
    }
}

#[derive(Default)]
pub(crate) struct CallLog {
    sent: Mutex<Vec<SentCall>>,
    unfinished: Arc<AtomicUsize>,
    landed: Arc<Mutex<Vec<usize>>>,
}

impl CallLog {
    pub(crate) fn sent(&self) -> Vec<SentCall> {
        locked(&self.sent).clone()
    }

    pub(crate) fn sizes(&self) -> Vec<usize> {
        locked(&self.sent).iter().map(|call| call.rows).collect()
    }

    pub(crate) fn landed(&self) -> Vec<usize> {
        locked(&self.landed).clone()
    }

    fn note(&self, rows: &[Vec<u32>], control: &[u32]) -> usize {
        let beside = self.unfinished.load(Ordering::SeqCst);
        let accompanied = rows.iter().any(|row| row == control);
        let mut sent = locked(&self.sent);
        sent.push(SentCall { rows: rows.len(), accompanied, beside });
        sent.len().saturating_sub(1)
    }
}

pub(crate) struct Faltering {
    pub(crate) inner: Arc<Fake>,
    pub(crate) log: CallLog,
    room: AtomicUsize,
    judging: Judging,
}

impl Faltering {
    pub(crate) fn over(inner: Arc<Fake>, judging: Judging) -> Arc<Self> {
        Arc::new(Self { inner, log: CallLog::default(), room: AtomicUsize::new(usize::MAX), judging })
    }

    pub(crate) fn hold_room(&self, calls: usize) {
        self.room.store(calls, Ordering::SeqCst);
    }
}

pub(crate) fn ended() -> WorkerFault {
    WorkerFault::Ended("the worker ended on it".to_owned())
}

pub(crate) fn word(fake: &Fake, word: &str) -> Result<u32, Box<dyn std::error::Error>> {
    Ok(*fake.tokens(word, TextRole::Passage)?.first().ok_or("a word has an id")?)
}

impl ModelSeam for Faltering {
    fn told(&self) -> ModelTold {
        self.inner.told()
    }

    fn standing(&self) -> ModelStanding {
        let standing = self.inner.standing();
        let out = self.log.unfinished.load(Ordering::SeqCst);
        let roomy = standing.roomy && out < self.room.load(Ordering::SeqCst);
        ModelStanding { roomy, ..standing }
    }

    fn owe(&self, owed: WorkOwed) {
        self.inner.owe(owed);
    }

    fn retire(&self) {
        self.inner.retire();
    }
}

impl Encoder for Faltering {
    fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        self.inner.tokens(text, role)
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let control = self.inner.tokens(CONTROL, TextRole::Passage)?;
        let call = self.log.note(&rows, &control);
        let pending = match (self.judging)(call, &rows) {
            Falter::Unsent(fault) => return Err(fault),
            Falter::Unanswered(fault) => Submitted::new(move || Err(fault)),
            Falter::Sound => {
                let (answer, landed) = (self.inner.submit(rows, urgency)?, Arc::clone(&self.log.landed));
                Submitted::new(move || {
                    locked(&landed).push(call);
                    answer.finish()
                })
            }
        };
        let unfinished = StillOut::over(&self.log.unfinished);
        Ok(Submitted::new(move || {
            drop(unfinished);
            pending.finish()
        }))
    }
}

use std::collections::BTreeMap;
use std::ops::{Deref, Range};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_encode::{
    CallShape, Encoder, ModelSeam, ModelStanding, ModelTold, Submitted, TextRole, Urgency, WorkOwed, WorkerFault,
};
use sift_sync::lent::Lent;

use crate::latch::Latch;
use crate::seam::FakeSeam;
use crate::tiny;

pub const FAKE_WIDTH: u32 = 128;
pub const FAKE_LONGEST: u32 = 4096;
const WIDE_SHAPE: u64 = 1 << 32;
const HOLD: Duration = Duration::from_secs(30);
const ENCODED_ROWS: u32 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fed {
    pub rows: u64,
    pub tokens: u64,
}

#[derive(Default)]
pub struct Manner {
    pub aliases: BTreeMap<String, String>,
    pub refused: Option<String>,
    pub unwound: Option<String>,
    pub failing_from: Option<u64>,
    pub unwinding_from: Option<u64>,
    pub pausing_at: Option<u64>,
    pub pausing_bulk_at: Option<u64>,
    pub mute: bool,
    pub failing_at: Option<u64>,
    pub ending_at: Option<u64>,
    pub closed_from: Option<u64>,
    pub crowded: Range<u64>,
    pub numberless: Option<String>,
    pub passing: Option<String>,
    pub hollow: Option<String>,
    pub most_rows: Option<u32>,
}

impl Manner {
    #[must_use]
    pub fn aliased(pairs: &[[&str; 2]]) -> Self {
        let aliases = pairs.iter().map(|[word, like]| ((*word).to_owned(), (*like).to_owned())).collect();
        Self { aliases, ..Self::default() }
    }
}

pub struct Fake {
    seam: FakeSeam,
    state: Arc<Faking>,
}

pub struct Faking {
    manner: Manner,
    released: Latch,
    calls: AtomicU64,
    sent: AtomicU64,
    ended: OnceLock<String>,
    retired: AtomicU64,
    rows: AtomicU64,
    tokens: AtomicU64,
    widest: AtomicU64,
    texts: Mutex<BTreeMap<Vec<u32>, u64>>,
}

impl Fake {
    #[must_use]
    pub fn new(key: &str) -> Self {
        Self::with(key, Manner::default())
    }

    #[must_use]
    pub fn with(key: &str, manner: Manner) -> Self {
        let told = ModelTold { package: Self::key(key), width: FAKE_WIDTH, longest: FAKE_LONGEST };
        let shape = CallShape { size: WIDE_SHAPE, rows: manner.most_rows.unwrap_or(ENCODED_ROWS) };
        let state = Faking {
            manner,
            released: Latch::default(),
            calls: AtomicU64::new(0),
            sent: AtomicU64::new(0),
            ended: OnceLock::new(),
            retired: AtomicU64::new(0),
            rows: AtomicU64::new(0),
            tokens: AtomicU64::new(0),
            widest: AtomicU64::new(0),
            texts: Mutex::default(),
        };
        Self { seam: FakeSeam::new(told, shape), state: Arc::new(state) }
    }

    #[must_use]
    pub fn key(key: &str) -> ContentHash {
        ContentHash::of(key.as_bytes())
    }

    #[must_use]
    pub const fn seam(&self) -> &FakeSeam {
        &self.seam
    }
}

impl Deref for Fake {
    type Target = Faking;

    fn deref(&self) -> &Faking {
        &self.state
    }
}

pub fn times(fake: &Fake, text: &str) -> Result<u64, WorkerFault> {
    let ids = fake.tokens(text, TextRole::Passage)?;
    Ok(locked(&fake.state.texts).get(&ids).copied().unwrap_or(0))
}

impl Faking {
    pub fn resume(&self) {
        self.released.release();
    }

    #[must_use]
    pub fn encoded(&self) -> Fed {
        Fed { rows: self.rows.load(Ordering::SeqCst), tokens: self.tokens.load(Ordering::SeqCst) }
    }

    #[must_use]
    pub fn widest(&self) -> u64 {
        self.widest.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn retired(&self) -> u64 {
        self.retired.load(Ordering::SeqCst)
    }

    #[must_use]
    pub fn broken(&self) -> Option<WorkerFault> {
        self.ended.get().cloned().map(WorkerFault::Ended)
    }

    fn end(&self, reason: String) -> WorkerFault {
        WorkerFault::Ended(self.ended.get_or_init(|| reason).clone())
    }

    fn pause(&self, call: u64, urgency: Urgency) {
        let paused = self.manner.pausing_at.is_some_and(|from| call >= from)
            || self.manner.pausing_bulk_at.is_some_and(|from| call >= from && urgency == Urgency::Bulk);
        if paused {
            self.released.closed_after(HOLD);
        }
    }

    fn fail(&self, call: u64) -> Result<(), WorkerFault> {
        if self.manner.unwinding_from.is_some_and(|from| call >= from) {
            std::panic::resume_unwind(Box::new(format!("the fake encoder broke at call {call}")));
        }
        if self.manner.ending_at.is_some_and(|from| call >= from) {
            return Err(self.end(format!("the fake encoder ended at call {call}")));
        }
        if self.manner.failing_from.is_some_and(|from| call >= from) || self.manner.failing_at == Some(call) {
            return Err(WorkerFault::Refused(format!("the fake encoder was told to fail, at call {call}")));
        }
        Ok(())
    }

    fn answered(&self, rows: &[Vec<u32>], urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        self.pause(call, urgency);
        self.fail(call)?;
        if self.manner.mute {
            return Ok(Vec::new());
        }
        self.rows.fetch_add(wide(rows.len()), Ordering::SeqCst);
        self.widest.fetch_max(wide(rows.len()), Ordering::SeqCst);
        self.tokens.fetch_add(rows.iter().map(|ids| wide(ids.len())).sum(), Ordering::SeqCst);
        let given: Vec<Vec<f32>> = rows.iter().map(|ids| self.given(ids)).collect();
        let mut texts = locked(&self.texts);
        for ids in rows {
            let times = texts.entry(ids.clone()).or_default();
            *times = times.saturating_add(1);
        }
        drop(texts);
        Ok(given)
    }

    fn given(&self, ids: &[u32]) -> Vec<f32> {
        let holds = |marked: &Option<String>| {
            marked.as_deref().is_some_and(|word| {
                ids.contains(&id(&self.manner.aliases, word))
                    || tiny::id(word).is_some_and(|known| ids.contains(&known))
            })
        };
        let mut given = vector(ids);
        let passing = holds(&self.manner.passing) && !locked(&self.texts).contains_key(ids);
        if passing || holds(&self.manner.numberless) {
            given.fill(f32::NAN);
        } else if holds(&self.manner.hollow) {
            given.fill(0.0);
            given.iter_mut().rev().take(1).for_each(|last| *last = 1.0);
        }
        given
    }
}

pub(crate) fn spoken(lowered: &str) -> Vec<&str> {
    lowered.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).collect()
}

pub(crate) fn id(aliases: &BTreeMap<String, String>, word: &str) -> u32 {
    let word = aliases.get(word).map_or(word, String::as_str);
    let [one, two, three, four, ..] = *ContentHash::of(word.as_bytes()).bytes();
    u32::from_le_bytes([one, two, three, four])
}

fn component(id: u32, place: u32) -> f32 {
    let mixed = ((u64::from(id) << 32) | u64::from(place)).wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    f32::from(u16::try_from((mixed ^ (mixed >> 31)) >> 48).unwrap_or(0)) / 32768.0 - 1.0
}

fn vector(ids: &[u32]) -> Vec<f32> {
    let mut sum: Vec<f32> = (0..FAKE_WIDTH).map(|place| ids.iter().map(|id| component(*id, place)).sum()).collect();
    let size = sum.iter().map(|value| value * value).sum::<f32>().sqrt();
    if size > 0.0 {
        for value in &mut sum {
            *value /= size;
        }
    }
    sum
}

impl ModelSeam for Fake {
    fn told(&self) -> ModelTold {
        self.seam.told()
    }

    fn standing(&self) -> ModelStanding {
        self.seam.standing()
    }

    fn owe(&self, owed: WorkOwed) {
        self.seam.record(owed);
    }

    fn retire(&self) {
        self.state.retired.fetch_add(1, Ordering::SeqCst);
    }
}

impl Encoder for Fake {
    fn tokens(&self, text: &str, _role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        let lowered = text.to_lowercase();
        let words = spoken(&lowered);
        let manner = &self.state.manner;
        if let Some(refused) = manner.refused.as_deref().filter(|refused| words.contains(refused)) {
            return Err(WorkerFault::Refused(format!("the fake tokenizer was told to refuse `{refused}`")));
        }
        if let Some(unwound) = manner.unwound.as_deref().filter(|unwound| words.contains(unwound)) {
            std::panic::resume_unwind(Box::new(format!("the fake tokenizer broke on `{unwound}`")));
        }
        Ok(words.into_iter().map(|word| id(&manner.aliases, word)).collect())
    }

    fn submit(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted, WorkerFault> {
        let sent = self.state.sent.fetch_add(1, Ordering::SeqCst);
        if self.state.manner.closed_from.is_some_and(|from| sent >= from) {
            return Err(self.state.end(format!("the fake encoder was closed at its call {sent}")));
        }
        if self.state.manner.crowded.contains(&sent) {
            return Err(WorkerFault::Crowded);
        }
        let state = Arc::clone(&self.state);
        Ok(Submitted::new(move || state.answered(&rows, urgency)))
    }
}

#[must_use]
pub fn at_hand(encoder: Arc<dyn Encoder>) -> Lent<dyn Encoder> {
    Lent::kept(encoder)
}

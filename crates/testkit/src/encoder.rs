use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_encode::{Encoder, Running, Urgency, WorkerFault};
use sift_proto::message::Model;

use crate::latch::Latch;

const WIDTH: u32 = 128;
const HOLD: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fed {
    pub rows: u64,
    pub tokens: u64,
}

pub struct Fake {
    model: Model,
    aliases: BTreeMap<String, String>,
    refused: Option<String>,
    unwound: Option<String>,
    failing_from: Option<u64>,
    unwinding_from: Option<u64>,
    pausing_at: Option<u64>,
    mute: bool,
    released: Latch,
    calls: AtomicU64,
    rows: AtomicU64,
    tokens: AtomicU64,
}

impl Fake {
    #[must_use]
    pub fn new(key: &str) -> Self {
        let model = Model {
            front: ContentHash::of(b"front"),
            weights: Self::key(key),
            width: WIDTH,
            most_tokens: 4096,
            ranks: false,
            device: "none".to_owned(),
        };
        Self {
            model,
            aliases: BTreeMap::new(),
            refused: None,
            unwound: None,
            failing_from: None,
            unwinding_from: None,
            pausing_at: None,
            mute: false,
            released: Latch::default(),
            calls: AtomicU64::new(0),
            rows: AtomicU64::new(0),
            tokens: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub fn key(key: &str) -> ContentHash {
        ContentHash::of(key.as_bytes())
    }

    #[must_use]
    pub fn aliased(mut self, word: &str, like: &str) -> Self {
        self.aliases.insert(word.to_owned(), like.to_owned());
        self
    }

    #[must_use]
    pub fn refusing(mut self, word: &str) -> Self {
        self.refused = Some(word.to_owned());
        self
    }

    #[must_use]
    pub fn unwinding(mut self, word: &str) -> Self {
        self.unwound = Some(word.to_owned());
        self
    }

    #[must_use]
    pub const fn failing_from(mut self, call: u64) -> Self {
        self.failing_from = Some(call);
        self
    }

    #[must_use]
    pub const fn unwinding_from(mut self, call: u64) -> Self {
        self.unwinding_from = Some(call);
        self
    }

    #[must_use]
    pub const fn pausing_at(mut self, call: u64) -> Self {
        self.pausing_at = Some(call);
        self
    }

    #[must_use]
    pub const fn mute(mut self) -> Self {
        self.mute = true;
        self
    }

    pub fn resume(&self) {
        self.released.release();
    }

    #[must_use]
    pub fn encoded(&self) -> Fed {
        Fed { rows: self.rows.load(Ordering::SeqCst), tokens: self.tokens.load(Ordering::SeqCst) }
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
    let mut sum: Vec<f32> = (0..WIDTH).map(|place| ids.iter().map(|id| component(*id, place)).sum()).collect();
    let size = sum.iter().map(|value| value * value).sum::<f32>().sqrt();
    if size > 0.0 {
        for value in &mut sum {
            *value /= size;
        }
    }
    sum
}

impl Running for Fake {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Encoder for Fake {
    fn tokens(&self, text: &str, _query: bool) -> Result<Vec<u32>, WorkerFault> {
        let lowered = text.to_lowercase();
        let words = spoken(&lowered);
        if let Some(refused) = self.refused.as_deref().filter(|refused| words.contains(refused)) {
            return Err(WorkerFault::Refused(format!("the fake tokenizer was told to refuse `{refused}`")));
        }
        if let Some(unwound) = self.unwound.as_deref().filter(|unwound| words.contains(unwound)) {
            std::panic::resume_unwind(Box::new(format!("the fake tokenizer broke on `{unwound}`")));
        }
        Ok(words.into_iter().map(|word| id(&self.aliases, word)).collect())
    }

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, WorkerFault> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.pausing_at.is_some_and(|from| call >= from) {
            let most = if let Urgency::Within(limit) = urgency { limit.min(HOLD) } else { HOLD };
            let late = self.released.closed_after(most) && most < HOLD;
            if late {
                return Err(WorkerFault::Late(most));
            }
        }
        if self.unwinding_from.is_some_and(|from| call >= from) {
            std::panic::resume_unwind(Box::new(format!("the fake encoder broke at call {call}")));
        }
        if self.failing_from.is_some_and(|from| call >= from) {
            return Err(WorkerFault::Refused(format!("the fake encoder was told to fail, at call {call}")));
        }
        if self.mute {
            return Ok(Vec::new());
        }
        self.rows.fetch_add(wide(rows.len()), Ordering::SeqCst);
        self.tokens.fetch_add(rows.iter().map(|ids| wide(ids.len())).sum(), Ordering::SeqCst);
        Ok(rows.iter().map(|ids| vector(ids)).collect())
    }
}

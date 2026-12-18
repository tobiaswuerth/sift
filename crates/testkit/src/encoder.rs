use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::{awaited, locked};
use sift_core::num::wide;
use sift_encode::{Encoder, Urgency};
use sift_proto::message::Model;

const WIDTH: u32 = 128;
const HOLD: Duration = Duration::from_secs(30);

/// An encoder without a model: a text is its lower-cased words, a word is an id, and a row's vector is the
/// normalised sum of one fixed pseudo-random vector per id, so texts that share words are near.
pub struct Fake {
    model: Model,
    aliases: BTreeMap<String, String>,
    refused: Option<String>,
    unwound: Option<String>,
    failing_from: Option<u64>,
    pausing_at: Option<u64>,
    mute: bool,
    released: (Mutex<bool>, Condvar),
    calls: AtomicU64,
    rows: AtomicU64,
    tokens: AtomicU64,
}

impl Fake {
    /// The model key of the encoder is derived from `key`: two fakes with different keys are different models.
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
            pausing_at: None,
            mute: false,
            released: (Mutex::new(false), Condvar::new()),
            calls: AtomicU64::new(0),
            rows: AtomicU64::new(0),
            tokens: AtomicU64::new(0),
        }
    }

    #[must_use]
    pub fn key(key: &str) -> ContentHash {
        ContentHash::of(key.as_bytes())
    }

    /// `word` gets the id of `like`, so that the two are the same to the model.
    #[must_use]
    pub fn aliased(mut self, word: &str, like: &str) -> Self {
        self.aliases.insert(word.to_owned(), like.to_owned());
        self
    }

    /// Tokenizing a text that holds `word` fails.
    #[must_use]
    pub fn refusing(mut self, word: &str) -> Self {
        self.refused = Some(word.to_owned());
        self
    }

    /// Tokenizing a text that holds `word` unwinds, as a library that panics would.
    #[must_use]
    pub fn unwinding(mut self, word: &str) -> Self {
        self.unwound = Some(word.to_owned());
        self
    }

    /// The `call`-th call of `encode` (counting from zero) and every later one fail.
    #[must_use]
    pub const fn failing_from(mut self, call: u64) -> Self {
        self.failing_from = Some(call);
        self
    }

    /// The `call`-th call of `encode` (counting from zero) and every later one wait until `resume` is called.
    #[must_use]
    pub const fn pausing_at(mut self, call: u64) -> Self {
        self.pausing_at = Some(call);
        self
    }

    /// `encode` answers with no vector at all.
    #[must_use]
    pub const fn mute(mut self) -> Self {
        self.mute = true;
        self
    }

    pub fn resume(&self) {
        *locked(&self.released.0) = true;
        self.released.1.notify_all();
    }

    /// The rows and the tokens encoded so far.
    #[must_use]
    pub fn encoded(&self) -> (u64, u64) {
        (self.rows.load(Ordering::SeqCst), self.tokens.load(Ordering::SeqCst))
    }
}

fn id(aliases: &BTreeMap<String, String>, word: &str) -> u32 {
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

impl Encoder for Fake {
    fn model(&self) -> &Model {
        &self.model
    }

    fn tokens(&self, text: &str, _query: bool) -> Result<Vec<u32>, String> {
        let lowered = text.to_lowercase();
        let words: Vec<&str> =
            lowered.split(|letter: char| !letter.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        if let Some(refused) = self.refused.as_deref().filter(|refused| words.contains(refused)) {
            return Err(format!("the fake tokenizer was told to refuse `{refused}`"));
        }
        if let Some(unwound) = self.unwound.as_deref().filter(|unwound| words.contains(unwound)) {
            std::panic::resume_unwind(Box::new(format!("the fake tokenizer broke on `{unwound}`")));
        }
        Ok(words.into_iter().map(|word| id(&self.aliases, word)).collect())
    }

    fn encode(&self, rows: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<Vec<f32>>, String> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if self.pausing_at.is_some_and(|from| call >= from) {
            let most = if let Urgency::Within(limit) = urgency { limit.min(HOLD) } else { HOLD };
            let released = awaited(&self.released.1, locked(&self.released.0), most, |released| !*released);
            let late = !*released && most < HOLD;
            drop(released);
            if late {
                return Err(format!("the fake encoder did not answer within {} ms", most.as_millis()));
            }
        }
        if self.failing_from.is_some_and(|from| call >= from) {
            return Err(format!("the fake encoder was told to fail, at call {call}"));
        }
        if self.mute {
            return Ok(Vec::new());
        }
        self.rows.fetch_add(wide(rows.len()), Ordering::SeqCst);
        self.tokens.fetch_add(rows.iter().map(|ids| wide(ids.len())).sum(), Ordering::SeqCst);
        Ok(rows.iter().map(|ids| vector(ids)).collect())
    }
}

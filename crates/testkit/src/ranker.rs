use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::wide;
use sift_encode::{Ranker, Running, Urgency, WorkerFault};
use sift_proto::message::{Model, ModelWork, Timing};

use crate::clock::Still;
use crate::encoder::{id, spoken};

const BETWEEN: u32 = u32::MAX;
const PATIENCE: Duration = Duration::from_secs(30);
pub(crate) const RANKED_ROWS: u32 = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub query: String,
    pub passage: String,
}

pub struct Expiry {
    pub clock: Arc<Still>,
    pub span: Duration,
}

#[derive(Default)]
pub struct Taste {
    pub refused: Option<String>,
    pub liked: Option<String>,
    pub unwound: Option<String>,
    pub expiring: Option<Expiry>,
}

pub struct FakeRanker {
    model: Model,
    taste: Taste,
    liked: Option<u32>,
    late: bool,
    fault: Option<WorkerFault>,
    asked: Mutex<Vec<Pairing>>,
    urged: Mutex<Vec<Urgency>>,
    ranked: AtomicU64,
}

impl FakeRanker {
    #[must_use]
    pub fn new(key: &str) -> Self {
        Self::with(key, Taste::default())
    }

    #[must_use]
    pub fn with(key: &str, taste: Taste) -> Self {
        let model = Model {
            front: ContentHash::of(b"front"),
            weights: ContentHash::of(key.as_bytes()),
            width: 0,
            most_tokens: 4096,
            most_rows: RANKED_ROWS,
            work: ModelWork::Ranks,
            device: "none".to_owned(),
            timing: Timing::default(),
        };
        let liked = taste.liked.as_deref().map(|word| id(&BTreeMap::new(), word));
        let (asked, urged) = (Mutex::default(), Mutex::default());
        Self { model, taste, liked, late: false, fault: None, asked, urged, ranked: AtomicU64::new(0) }
    }

    #[must_use]
    pub const fn late(mut self) -> Self {
        self.late = true;
        self
    }

    #[must_use]
    pub fn faulty(self, fault: WorkerFault) -> Self {
        Self { fault: Some(fault), ..self }
    }

    #[must_use]
    pub fn asked(&self) -> Vec<Pairing> {
        locked(&self.asked).clone()
    }

    #[must_use]
    pub fn urged(&self) -> Vec<Urgency> {
        locked(&self.urged).clone()
    }

    #[must_use]
    pub fn ranked(&self) -> u64 {
        self.ranked.load(Ordering::SeqCst)
    }
}

fn ids(text: &str) -> Vec<u32> {
    let lowered = text.to_lowercase();
    spoken(&lowered).into_iter().map(|word| id(&BTreeMap::new(), word)).collect()
}

const LIKED: f32 = 10.0;

fn scored(pair: &[u32], liked: Option<u32>) -> f32 {
    let mut halves = pair.split(|number| *number == BETWEEN);
    let (query, passage) = (halves.next().unwrap_or_default(), halves.next().unwrap_or_default());
    let common = passage.iter().filter(|number| query.contains(number)).count();
    let bonus = if liked.is_some_and(|word| passage.contains(&word)) { LIKED } else { 0.0 };
    f32::from(u16::try_from(common).unwrap_or(u16::MAX)) + bonus
}

impl Running for FakeRanker {
    fn model(&self) -> &Model {
        &self.model
    }
}

impl Ranker for FakeRanker {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault> {
        locked(&self.asked).push(Pairing { query: query.to_owned(), passage: passage.to_owned() });
        if let Some(expiry) = &self.taste.expiring {
            expiry.clock.advance(expiry.span);
        }
        if let Some(word) =
            self.taste.unwound.as_deref().filter(|word| ids(passage).contains(&id(&BTreeMap::new(), word)))
        {
            std::panic::resume_unwind(Box::new(format!("the fake ranker broke on `{word}`")));
        }
        Ok(ids(query).into_iter().chain([BETWEEN]).chain(ids(passage)).collect())
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Vec<f32>, WorkerFault> {
        locked(&self.urged).push(urgency);
        if self.late {
            let most = if let Urgency::Within(limit) = urgency { limit } else { PATIENCE };
            return Err(WorkerFault::Late(most));
        }
        if let Some(fault) = &self.fault {
            return Err(fault.clone());
        }
        if let Some(reason) = &self.taste.refused {
            return Err(WorkerFault::Refused(reason.clone()));
        }
        self.ranked.fetch_add(wide(pairs.len()), Ordering::SeqCst);
        Ok(pairs.iter().map(|pair| scored(pair, self.liked)).collect())
    }
}

use std::collections::BTreeMap;
use std::ops::Deref;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::{thin, wide};
use sift_encode::{CallShape, ModelSeam, ModelStanding, ModelTold, Ranker, Submitted, Urgency, WorkerFault};

use crate::encoder::{FAKE_LONGEST, id, spoken};
use crate::seam::FakeSeam;

const BETWEEN: u32 = u32::MAX;
const RANKED_ROWS: u32 = 100;
const RANKED_SIZE: u64 = 1 << 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub query: String,
    pub passage: String,
}

#[derive(Default)]
pub struct Taste {
    pub refused: Option<String>,
    pub liked: Option<String>,
    pub nudged: Option<String>,
    pub unwound: Option<String>,
    pub swayed: bool,
}

pub struct Tasting {
    taste: Taste,
    liked: Option<u32>,
    fault: Option<WorkerFault>,
    asked: Mutex<Vec<Pairing>>,
    urged: Mutex<Vec<Urgency>>,
    ranked: AtomicU64,
}

pub struct FakeRanker {
    seam: FakeSeam,
    tasting: Tasting,
}

impl FakeRanker {
    #[must_use]
    pub fn new(key: &str) -> Self {
        Self::with(key, Taste::default())
    }

    #[must_use]
    pub fn with(key: &str, taste: Taste) -> Self {
        let told = ModelTold { package: ContentHash::of(key.as_bytes()), width: 0, longest: FAKE_LONGEST };
        let shape = CallShape { size: RANKED_SIZE, rows: RANKED_ROWS };
        let liked = taste.liked.as_deref().map(|word| id(&BTreeMap::new(), word));
        let (asked, urged) = (Mutex::default(), Mutex::default());
        let tasting = Tasting { taste, liked, fault: None, asked, urged, ranked: AtomicU64::new(0) };
        Self { seam: FakeSeam::new(told, shape), tasting }
    }

    #[must_use]
    pub fn faulty(mut self, fault: WorkerFault) -> Self {
        self.tasting.fault = Some(fault);
        self
    }

    #[must_use]
    pub const fn seam(&self) -> &FakeSeam {
        &self.seam
    }
}

impl Deref for FakeRanker {
    type Target = Tasting;

    fn deref(&self) -> &Tasting {
        &self.tasting
    }
}

impl Tasting {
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
const SWAYS: u32 = 1 << 8;
const SWAY: f32 = 0.125;

fn scored(pair: &[u32], liked: Option<u32>, nudged: Option<u32>) -> f32 {
    let mut halves = pair.split(|number| *number == BETWEEN);
    let (query, passage) = (halves.next().unwrap_or_default(), halves.next().unwrap_or_default());
    let common = passage.iter().filter(|number| query.contains(number)).count();
    let bonus = if liked.is_some_and(|word| passage.contains(&word)) { LIKED } else { 0.0 };
    let score = f32::from(u16::try_from(common).unwrap_or(u16::MAX)) + bonus;
    if nudged.is_some_and(|word| passage.contains(&word)) { score.next_up() } else { score }
}

fn sway(pair: &[u32], call: &[Vec<u32>]) -> f32 {
    let longest = call.iter().map(Vec::len).max().unwrap_or(0);
    let shape = [call.len(), longest].map(thin);
    let mixed = shape.iter().chain(pair).fold(0_u32, |mixed, number| mixed.rotate_left(5).wrapping_add(*number));
    f32::from(u16::try_from(mixed.rem_euclid(SWAYS)).unwrap_or(0)) * SWAY
}

impl ModelSeam for FakeRanker {
    fn told(&self) -> ModelTold {
        self.seam.told()
    }

    fn standing(&self) -> ModelStanding {
        self.seam.standing()
    }
}

impl Ranker for FakeRanker {
    fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault> {
        let Tasting { taste, asked, .. } = &self.tasting;
        locked(asked).push(Pairing { query: query.to_owned(), passage: passage.to_owned() });
        if let Some(word) = taste.unwound.as_deref().filter(|word| ids(passage).contains(&id(&BTreeMap::new(), word))) {
            std::panic::resume_unwind(Box::new(format!("the fake ranker broke on `{word}`")));
        }
        Ok(ids(query).into_iter().chain([BETWEEN]).chain(ids(passage)).collect())
    }

    fn rank(&self, pairs: Vec<Vec<u32>>, urgency: Urgency) -> Result<Submitted<Vec<f32>>, WorkerFault> {
        let Tasting { taste, liked, fault, urged, ranked, .. } = &self.tasting;
        locked(urged).push(urgency);
        if let Some(fault) = fault {
            return Err(fault.clone());
        }
        if let Some(reason) = &taste.refused {
            return Err(WorkerFault::Refused(reason.clone()));
        }
        ranked.fetch_add(wide(pairs.len()), Ordering::SeqCst);
        let swaying = |pair: &[u32]| if taste.swayed { sway(pair, &pairs) } else { 0.0 };
        let nudged = taste.nudged.as_deref().map(|word| id(&BTreeMap::new(), word));
        let scores: Vec<f32> = pairs.iter().map(|pair| scored(pair, *liked, nudged) + swaying(pair)).collect();
        Ok(Submitted::new(move || Ok(scores)))
    }
}

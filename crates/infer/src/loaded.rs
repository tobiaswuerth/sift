use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::at;
use sift_core::time::Clock;
use sift_model::formula::Purpose;
use sift_model::package::Package;
use sift_proto::message::{Timing, TimingShape};

use crate::session::{Breakdown, Choice, Course, Runtime, Session};

const TIMED_ROWS: [u32; 3] = [1, 8, 32];
const TIMED_TOKENS: [u32; 2] = [8, 64];

#[derive(Clone)]
pub struct Loaded {
    session: Arc<Mutex<Session>>,
    device: &'static str,
    ranks: bool,
    most_rows: u32,
    most_tokens: u32,
}

impl Loaded {
    pub fn load(package: &Package, runtime: &Runtime, choice: Choice) -> Result<Self, Breakdown> {
        let session = runtime.session(package, choice)?;
        let device = if session.course() == Course::Cpu { "cpu" } else { "cuda:0" };
        let formula = package.formula();
        Ok(Self {
            session: Arc::new(Mutex::new(session)),
            device,
            ranks: formula.kind == Purpose::Ranking,
            most_rows: formula.most_rows(),
            most_tokens: formula.most_tokens,
        })
    }

    #[must_use]
    pub const fn device(&self) -> &'static str {
        self.device
    }

    #[must_use]
    pub const fn most_rows(&self) -> u32 {
        self.most_rows
    }

    pub fn embed(&self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        let vectors = locked(&self.session).embed(rows)?;
        Ok(vectors.into_iter().flatten().collect())
    }

    pub fn score(&self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        if !self.ranks {
            return Err(Breakdown::Unranked);
        }
        locked(&self.session).score(rows)
    }

    pub fn measure(&self, clock: &dyn Clock) -> Result<Timing, Breakdown> {
        let first = TIMED_TOKENS[0].min(self.most_tokens).max(1);
        self.exercise(&batch(1, first))?;
        let mut shapes = Vec::new();
        for rows in TIMED_ROWS {
            for tokens in TIMED_TOKENS {
                let rows = rows.min(self.most_rows);
                let tokens = tokens.min(self.most_tokens).max(1);
                let started = clock.now();
                self.exercise(&batch(rows, tokens))?;
                let elapsed = clock.now().since(started);
                let micros = u32::try_from(elapsed.as_micros().max(1)).unwrap_or(u32::MAX);
                shapes.push(TimingShape { rows, tokens, micros });
            }
        }
        Ok(Timing { shapes })
    }

    fn exercise(&self, rows: &[Vec<u32>]) -> Result<(), Breakdown> {
        let mut session = locked(&self.session);
        if self.ranks { session.score(rows).map(drop) } else { session.embed(rows).map(drop) }
    }
}

fn batch(rows: u32, tokens: u32) -> Vec<Vec<u32>> {
    vec![vec![1_u32; at(tokens)]; at(rows)]
}

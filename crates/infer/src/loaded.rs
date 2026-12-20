use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_model::formula::Purpose;
use sift_model::package::Package;

use crate::session::{Breakdown, Choice, Course, Runtime, Session};

#[derive(Clone)]
pub struct Loaded {
    session: Arc<Mutex<Session>>,
    device: &'static str,
    ranks: bool,
}

impl Loaded {
    pub fn load(package: &Package, runtime: &Runtime, choice: Choice) -> Result<Self, Breakdown> {
        let session = runtime.session(package, choice)?;
        let device = if session.course() == Course::Cpu { "cpu" } else { "cuda:0" };
        let ranks = package.formula().kind == Purpose::Ranking;
        Ok(Self { session: Arc::new(Mutex::new(session)), device, ranks })
    }

    #[must_use]
    pub const fn device(&self) -> &'static str {
        self.device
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
}

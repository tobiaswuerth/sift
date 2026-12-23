use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::at;
use sift_core::time::Clock;
use sift_model::formula::Purpose;
use sift_model::package::Package;
use sift_proto::message::{Timing, TimingShape};

use crate::session::{Breakdown, Choice, Course, Runtime, Session};
use crate::tether::Vigil;

const TIMED_ROWS: [u32; 3] = [1, 8, 32];
const TIMED_TOKENS: [u32; 2] = [8, 64];

struct Makings {
    package: Package,
    runtime: Runtime,
    device: Choice,
}

#[derive(Clone)]
pub struct Loaded {
    seat: Arc<Mutex<Option<Session>>>,
    makings: Arc<Makings>,
    vigil: Option<Arc<Vigil>>,
    device: &'static str,
    ranks: bool,
    most_rows: u32,
    most_tokens: u32,
}

impl Loaded {
    pub fn load(package: &Package, runtime: &Runtime, choice: Choice) -> Result<Self, Breakdown> {
        let session = runtime.session(package, choice)?;
        let on_cpu = session.course() == Course::Cpu;
        let formula = package.formula();
        let makings = Makings {
            package: package.clone(),
            runtime: runtime.clone(),
            device: if on_cpu { Choice::Cpu } else { Choice::Gpu },
        };
        Ok(Self {
            seat: Arc::new(Mutex::new(Some(session))),
            makings: Arc::new(makings),
            vigil: None,
            device: if on_cpu { "cpu" } else { "cuda:0" },
            ranks: formula.kind == Purpose::Ranking,
            most_rows: formula.most_rows(),
            most_tokens: formula.most_tokens,
        })
    }

    #[must_use]
    pub fn watched(self, vigil: Vigil) -> Self {
        vigil.attend();
        Self { vigil: Some(Arc::new(vigil)), ..self }
    }

    fn run<T>(&self, call: impl FnOnce(&mut Session) -> Result<T, Breakdown>) -> Result<T, Breakdown> {
        let mut seat = locked(&self.seat);
        let running = self.vigil.as_deref().map(Vigil::running);
        let mut session = match seat.take() {
            Some(session) => session,
            None => self.makings.runtime.session(&self.makings.package, self.makings.device)?,
        };
        let answered = call(&mut session);
        if answered.as_ref().err().is_none_or(Breakdown::harmless) {
            *seat = Some(session);
        }
        drop(running);
        answered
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
        let vectors = self.run(|session| session.embed(rows))?;
        Ok(vectors.into_iter().flatten().collect())
    }

    pub fn score(&self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        if !self.ranks {
            return Err(Breakdown::Unranked);
        }
        self.run(|session| session.score(rows))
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
        self.run(|session| if self.ranks { session.score(rows).map(drop) } else { session.embed(rows).map(drop) })
    }
}

fn batch(rows: u32, tokens: u32) -> Vec<Vec<u32>> {
    vec![vec![1_u32; at(tokens)]; at(rows)]
}

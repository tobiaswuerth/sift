use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_model::package::Package;
use sift_proto::message::Timing;

use crate::session::batches::CallDue;
use crate::session::{Breakdown, Runtime, Session, meaningless, scoreless};
use crate::tether::Vigil;
use crate::timing::{Largest, measured};
use crate::turns::{CallerLine, Turns};

struct Makings {
    package: Package,
    runtime: Runtime,
    route: ModelRoute,
}

#[derive(Clone)]
pub struct Loaded {
    seat: Arc<Mutex<Option<Session>>>,
    turns: Arc<Turns>,
    makings: Arc<Makings>,
    vigil: Option<Arc<Vigil>>,
    due: Option<CallDue>,
    ranks: bool,
    device: String,
    most_rows: u32,
    most_tokens: u32,
}

pub(crate) fn hurried(model: &Loaded, due: CallDue) -> Loaded {
    Loaded { due: Some(due), ..model.clone() }
}

impl Loaded {
    pub fn load(package: &Package, runtime: &Runtime, route: ModelRoute) -> Result<Self, Breakdown> {
        let session = runtime.session(package, route)?;
        let (formula, device) = (package.formula(), route.sized(session.rows()));
        let makings = Makings { package: package.clone(), runtime: runtime.clone(), route };
        Ok(Self {
            seat: Arc::new(Mutex::new(Some(session))),
            turns: Arc::default(),
            makings: Arc::new(makings),
            vigil: None,
            due: None,
            ranks: formula.kind == Purpose::Ranking,
            device,
            most_rows: formula.most_rows(),
            most_tokens: formula.most_tokens,
        })
    }

    #[must_use]
    pub fn watched(self, vigil: Vigil) -> Self {
        vigil.attend();
        Self { vigil: Some(Arc::new(vigil)), ..self }
    }

    #[must_use]
    pub fn line(&self) -> CallerLine {
        CallerLine::of(&self.turns)
    }

    fn run<T>(&self, call: impl FnOnce(&mut Session) -> Result<T, Breakdown>) -> Result<T, Breakdown> {
        let mut seat = locked(&self.seat);
        let running = self.vigil.as_deref().map(Vigil::running);
        let mut session = match seat.take() {
            Some(session) => session,
            None => self.makings.runtime.session(&self.makings.package, self.makings.route)?,
        };
        session.due.clone_from(&self.due);
        let answered = call(&mut session);
        if answered.as_ref().err().is_none_or(Breakdown::harmless) {
            *seat = Some(session);
        }
        drop(running);
        answered
    }

    #[must_use]
    pub fn device(&self) -> &str {
        &self.device
    }

    #[must_use]
    pub const fn most_rows(&self) -> u32 {
        self.most_rows
    }

    pub fn embed(&self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        if self.ranks {
            return Err(Breakdown::Unembedded);
        }
        let vectors = self.run(|session| {
            let vectors = session.answers(rows)?;
            if meaningless(&vectors) {
                session.embed(&control(&self.makings.package))?;
            }
            Ok(vectors)
        })?;
        Ok(vectors.into_iter().flatten().collect())
    }

    pub fn score(&self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        if !self.ranks {
            return Err(Breakdown::Unranked);
        }
        self.run(|session| {
            let scores = session.scores(rows)?;
            if scoreless(&scores) {
                session.score(&control(&self.makings.package))?;
            }
            Ok(scores)
        })
    }

    pub fn measure(&self, clock: &dyn Clock) -> Result<Timing, Breakdown> {
        let largest = Largest { rows: self.most_rows, tokens: self.most_tokens };
        measured(largest, clock, |rows| self.exercise(rows))
    }

    fn exercise(&self, rows: &[Vec<u32>]) -> Result<(), Breakdown> {
        self.run(|session| if self.ranks { session.score(rows).map(drop) } else { session.embed(rows).map(drop) })
    }
}

fn control(package: &Package) -> Vec<Vec<u32>> {
    let rows = package.reference().cases().iter().map(|case| &case.ids);
    rows.min_by_key(|row| row.len()).cloned().into_iter().collect()
}

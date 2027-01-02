use sift_model::formula::Purpose;
use sift_model::package::Package;

use crate::session::{Breakdown, Session, meaningless, scoreless};

pub struct Loaded {
    session: Session,
    control: Vec<Vec<u32>>,
    ranks: bool,
    width: u32,
}

fn control(package: &Package) -> Vec<Vec<u32>> {
    let rows = package.reference().cases().iter().map(|case| &case.ids);
    rows.min_by_key(|row| row.len()).cloned().into_iter().collect()
}

impl Loaded {
    #[must_use]
    pub fn of(session: Session, package: &Package) -> Self {
        let formula = package.formula();
        Self { session, control: control(package), ranks: formula.kind == Purpose::Ranking, width: formula.width }
    }

    #[must_use]
    pub const fn rows(&self) -> usize {
        self.session.rows()
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    pub fn meet_lone_rows(&mut self) -> Result<(), Breakdown> {
        let lengths = if self.ranks { Vec::new() } else { self.session.lone_lengths() };
        self.session.meet(&lengths)
    }

    pub fn embed(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        if self.ranks {
            return Err(Breakdown::Unembedded);
        }
        let vectors = self.session.answers(rows)?;
        if meaningless(&vectors) {
            self.session.embed(&self.control)?;
        }
        Ok(vectors.into_iter().flatten().collect())
    }

    pub fn score(&mut self, rows: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
        if !self.ranks {
            return Err(Breakdown::Unranked);
        }
        let scores = self.session.scores(rows)?;
        if scoreless(&scores) {
            self.session.score(&self.control)?;
        }
        Ok(scores)
    }
}

use sift_model::formula::Purpose;
use sift_model::package::Package;
use sift_proto::calls::AnswerWork;

use crate::session::ranking::ranked;
use crate::session::{Breakdown, SearchSessions, Session, meaningless, scoreless};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowsWork {
    Encode(Vec<Vec<u32>>),
    Rank(Vec<Vec<u32>>),
}

pub struct Loaded {
    session: Session,
    beside: Vec<Session>,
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
        Self {
            session,
            beside: Vec::new(),
            control: control(package),
            ranks: formula.kind == Purpose::Ranking,
            width: formula.width,
        }
    }

    #[must_use]
    pub fn searching(sessions: SearchSessions, package: &Package) -> Self {
        let SearchSessions { first, beside } = sessions;
        Self { beside, ..Self::of(first, package) }
    }

    pub fn answer(&mut self, work: &RowsWork) -> Result<AnswerWork, Breakdown> {
        match work {
            RowsWork::Encode(rows) => Ok(AnswerWork::Vectors { width: self.width, values: self.embed(rows)? }),
            RowsWork::Rank(pairs) => Ok(AnswerWork::Scores { values: self.score(pairs)? }),
        }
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
        let scores = ranked(&mut self.session, &mut self.beside, rows)?;
        if scoreless(&scores) {
            self.session.score(&self.control)?;
        }
        Ok(scores)
    }
}

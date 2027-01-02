use std::cmp::Reverse;

use sift_sched::pool::{Crew, shared_out};

use super::levels::{Level, levels};
use super::padding::Bounds;
use super::{Breakdown, Produced, Session, fault};

const RANKS_THREAD: &str = "sift-model-ranks";

struct PlaceScored {
    place: usize,
    score: f32,
}

struct ScoreRun {
    tokens: usize,
    level: Level,
}

impl ScoreRun {
    fn cut(tokens: usize, level: &Level, most: usize) -> Vec<Self> {
        let parts = level.rows.chunks(most).zip(level.places.chunks(most));
        let run = |(rows, places): (&[Vec<u32>], &[usize])| Self {
            tokens,
            level: Level { rows: rows.to_vec(), places: places.to_vec() },
        };
        parts.map(run).collect()
    }

    const fn area(&self) -> usize {
        self.tokens.saturating_mul(self.level.rows.len())
    }
}

pub(crate) fn ranked(first: &mut Session, beside: &mut [Session], pairs: &[Vec<u32>]) -> Result<Vec<f32>, Breakdown> {
    first.admit(pairs)?;
    let limits = first.limits();
    let cut = |(tokens, level): (usize, Level)| ScoreRun::cut(tokens, &level, limits.rows.max(1));
    let mut runs: Vec<ScoreRun> = levels(pairs, limits.most()).into_iter().flat_map(cut).collect();
    runs.sort_by_key(|run| Reverse(run.area()));
    let scored = |session: &mut Session, run: ScoreRun| -> Result<Vec<PlaceScored>, Breakdown> {
        let scores = scored_at(session, &run.level.rows, run.tokens)?;
        Ok(run.level.places.into_iter().zip(scores).map(|(place, score)| PlaceScored { place, score }).collect())
    };
    let mut made = Vec::with_capacity(pairs.len());
    for run in shared_out(RANKS_THREAD, Crew { first, beside }, runs, scored).map_err(fault)? {
        made.extend(run?);
    }
    made.sort_by_key(|one| one.place);
    Ok(made.into_iter().map(|one| one.score).collect())
}

fn scored_at(session: &mut Session, rows: &[Vec<u32>], tokens: usize) -> Result<Vec<f32>, Breakdown> {
    let Produced { width, values } = session.run(rows, Bounds { fewest: tokens, ..session.bounds })?;
    if width == 1 {
        return Ok(values);
    }
    Err(Breakdown::Shape(format!("one score a row needs width 1, the graph answers {width}")))
}

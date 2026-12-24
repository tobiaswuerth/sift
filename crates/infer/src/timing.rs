use sift_core::num::at;
use sift_core::time::Clock;
use sift_proto::message::{Timing, TimingShape};

use crate::session::Breakdown;

const TIMED_ROWS: [u32; 3] = [1, 8, 32];
const TIMED_TOKENS: [u32; 2] = [8, 64];
const TIMED_TOKEN: u32 = 1;

#[derive(Clone, Copy)]
pub struct Largest {
    pub rows: u32,
    pub tokens: u32,
}

pub fn measured(
    largest: Largest,
    clock: &dyn Clock,
    mut run: impl FnMut(&[Vec<u32>]) -> Result<(), Breakdown>,
) -> Result<Timing, Breakdown> {
    let mut shapes = Vec::new();
    for rows in TIMED_ROWS.map(|rows| rows.min(largest.rows)) {
        for tokens in TIMED_TOKENS.map(|tokens| tokens.min(largest.tokens)) {
            let batch = vec![vec![TIMED_TOKEN; at(tokens)]; at(rows)];
            run(&batch)?;
            let started = clock.now();
            run(&batch)?;
            let elapsed = clock.now().since(started);
            let micros = u32::try_from(elapsed.as_micros().max(1)).unwrap_or(u32::MAX);
            shapes.push(TimingShape { rows, tokens, micros });
        }
    }
    Ok(Timing { shapes })
}

use sift_proto::lengths::RowLengths;

use crate::formula::Purpose;
use crate::rung::{Rung, WORKER_MEMORY, memory, usual};

pub const USUAL_CALL: Rung = Rung { rows: 16, tokens: 256 };
pub const RANKED_STEP: u32 = 128;
const EMBEDDED_STEP: u32 = 16;
const LONG_ROW_PARTS: u32 = 32;
const LONG_SEARCH_PARTS: u32 = 8;
const RANKED_CALL_ROWS: [u32; ROW_STEPS] = [5, 10, 15, 20];
const RANKING_SESSIONS: u32 = 2;
const PHRASED_ROWS: [u32; ROW_STEPS] = [1, 5, 20, 20];
const PHRASED_CALL: Rung = Rung { rows: 20, tokens: 128 };
pub const ROW_STEPS: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FullCalls {
    pub lengths: RowLengths,
    pub steps: [u32; ROW_STEPS],
    pub area: u32,
    pub sessions: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreparedRows {
    pub bulk: Option<FullCalls>,
    pub searches: FullCalls,
}

impl PreparedRows {
    #[must_use]
    pub const fn of(purpose: Purpose, largest: Rung) -> Self {
        let Rung { rows, tokens: most } = largest;
        match purpose {
            Purpose::Embedding => {
                let lengths = RowLengths { most, step: EMBEDDED_STEP, parts: LONG_ROW_PARTS };
                let area = USUAL_CALL.rows.saturating_mul(USUAL_CALL.tokens);
                let bulk = Some(FullCalls { lengths, steps: [rows; ROW_STEPS], area, sessions: 1 });
                let together = PHRASED_CALL.rows.saturating_mul(PHRASED_CALL.tokens);
                let lone = RowLengths { parts: LONG_SEARCH_PARTS, ..lengths };
                Self { bulk, searches: FullCalls { lengths: lone, steps: PHRASED_ROWS, area: together, sessions: 1 } }
            }
            Purpose::Ranking => {
                let lengths = RowLengths { most, step: RANKED_STEP, parts: LONG_ROW_PARTS };
                let area = usual(purpose).saturating_mul(most);
                Self {
                    bulk: None,
                    searches: FullCalls { lengths, steps: RANKED_CALL_ROWS, area, sessions: RANKING_SESSIONS },
                }
            }
        }
    }

    #[must_use]
    pub fn needs(&self, purpose: Purpose, weights: u64) -> u64 {
        let a_token = memory(purpose).a_token;
        let needed = |calls: &FullCalls| {
            let largest = u64::from(calls.area.max(calls.lengths.most));
            largest.saturating_mul(a_token).saturating_add(weights).saturating_mul(u64::from(calls.sessions))
        };
        let sessions = self.bulk.iter().chain(std::iter::once(&self.searches)).map(needed);
        sessions.fold(WORKER_MEMORY, u64::saturating_add)
    }
}

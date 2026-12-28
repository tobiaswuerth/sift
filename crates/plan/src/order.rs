use sift_core::time::Moment;

use crate::backlog::Backlog;
use crate::hosting::ModelId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waits {
    pub model: ModelId,
    pub search: bool,
    pub each: f64,
    pub backlog: Backlog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InHand {
    pub searches: u32,
    pub bulk: u32,
}

#[must_use]
pub fn next_call(waits: &[Waits], in_hand: InHand, now: Moment) -> Option<usize> {
    if in_hand.searches > 0 || in_hand.bulk > 0 {
        return None;
    }
    if let Some(first) = waits.iter().position(|call| call.search) {
        return Some(first);
    }
    let index = |call: &Waits| call.backlog.owed(sift_core::num::real(call.backlog.units), now).index(call.each, 0.0);
    let ranked = waits.iter().enumerate().map(|(place, call)| (index(call), place));
    ranked.max_by(|one, other| one.0.total_cmp(&other.0).then(other.1.cmp(&one.1))).map(|(_, place)| place)
}

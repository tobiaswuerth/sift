use std::cmp::Reverse;
use std::collections::BinaryHeap;

use sift_core::num::{at, thin};
use sift_core::rows::RowSet;
use sift_core::score::weighed;

use crate::rows::RANGE;
use crate::words::List;

pub struct Wanted {
    pub list: List,
    pub rarity: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Found {
    pub row: u32,
    pub score: f64,
}

pub struct Best {
    pub found: Vec<Found>,
    pub whole: bool,
}

pub fn best(wanted: &[Wanted], barred: &RowSet, most: usize, late: &mut dyn FnMut() -> bool) -> Best {
    let mut bounds = vec![0.0_f64; at(barred.rows().div_ceil(RANGE))];
    for term in wanted {
        for head in &term.list.heads {
            let Some(bound) = bounds.get_mut(at(head.range)) else { continue };
            *bound += weighed(term.rarity, head.most);
        }
    }
    let reachable = bounds.iter().enumerate().filter(|(_, bound)| **bound > 0.0);
    let mut order: Vec<(f64, u32)> = reachable.map(|(range, bound)| (*bound, thin(range))).collect();
    order.sort_unstable_by(|one, other| other.0.total_cmp(&one.0).then(one.1.cmp(&other.1)));
    let mut top: BinaryHeap<(Reverse<u64>, u32)> = BinaryHeap::new();
    let mut whole = true;
    for (bound, range) in order {
        if top.len() >= most && top.peek().is_none_or(|(Reverse(worst), _)| bound.to_bits() < *worst) {
            break;
        }
        if late() {
            whole = false;
            break;
        }
        for found in scored(wanted, range).into_iter().filter(|found| !barred.contains(found.row)) {
            top.push((Reverse(found.score.to_bits()), found.row));
            if top.len() > most {
                top.pop();
            }
        }
    }
    let ranked = top.into_sorted_vec().into_iter();
    Best { found: ranked.map(|(Reverse(score), row)| Found { row, score: f64::from_bits(score) }).collect(), whole }
}

fn scored(wanted: &[Wanted], range: u32) -> Vec<Found> {
    let mut sums = [0.0_f64; 128];
    let mut seen = [false; 128];
    for term in wanted {
        let place = term.list.heads.partition_point(|head| head.range < range);
        let head = term.list.heads.get(place).filter(|head| head.range == range);
        for hit in head.into_iter().flat_map(|head| term.list.hits(head)) {
            let slot = usize::from(hit.offset);
            if let Some((sum, seen)) = sums.get_mut(slot).zip(seen.get_mut(slot)) {
                *sum += weighed(term.rarity, hit.impact);
                *seen = true;
            }
        }
    }
    let held = sums.iter().zip(seen).enumerate().filter(|(_, (_, seen))| *seen);
    held.map(|(offset, (score, _))| Found {
        row: range.saturating_mul(RANGE).saturating_add(thin(offset)),
        score: *score,
    })
    .collect()
}

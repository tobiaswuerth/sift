use std::iter;

use crate::lines::grey::GreyPage;
use crate::lines::spans::{floored, measure};
use crate::lines::spots::{CellRun, SpotBounds, spots};

const TONE_REACH: usize = 15;
const TONE_SIDE: usize = 2 * TONE_REACH + 1;
const TONE_CELLS: u32 = 961;
const DARKER_BY: u32 = 12;
const LEAST_RULE: usize = 60;
const RULE_SHARE: f64 = 0.08;
const WIDEST_RULE: usize = 12;
const PAGE_MARGIN: usize = 15;

struct NearTones {
    sums: Vec<u32>,
}

impl NearTones {
    fn around(page: &GreyPage) -> Self {
        let mut near = Self { sums: vec![0; page.width()] };
        for _ in 0..=TONE_REACH {
            near.enter(page.row(0));
        }
        for row in 1..=TONE_REACH {
            near.enter(page.row(row.min(page.height().saturating_sub(1))));
        }
        near
    }

    fn enter(&mut self, row: &[u8]) {
        for (sum, byte) in self.sums.iter_mut().zip(row) {
            *sum = sum.saturating_add(u32::from(*byte));
        }
    }

    fn leave(&mut self, row: &[u8]) {
        for (sum, byte) in self.sums.iter_mut().zip(row) {
            *sum = sum.saturating_sub(u32::from(*byte));
        }
    }

    fn totals(&self) -> impl Iterator<Item = u32> {
        let edge = |sum: Option<&u32>| iter::repeat_n(sum.copied().unwrap_or(0), TONE_REACH);
        let padded = || edge(self.sums.first()).chain(self.sums.iter().copied()).chain(edge(self.sums.last()));
        let start: u32 = padded().take(TONE_SIDE).sum();
        let steps = padded().skip(TONE_SIDE).zip(padded());
        let moved = steps.scan(start, |total, (coming, going)| {
            *total = total.saturating_add(coming).saturating_sub(going);
            Some(*total)
        });
        iter::once(start).chain(moved)
    }
}

const fn dark(byte: u32, total: u32) -> bool {
    let doubled = total.saturating_mul(2).saturating_add(TONE_CELLS);
    doubled >= byte.saturating_add(DARKER_BY).saturating_mul(2 * TONE_CELLS)
}

fn strokes(page: &GreyPage, least: usize) -> Vec<CellRun> {
    let mut near = NearTones::around(page);
    let mut lengths = vec![0_usize; page.width()];
    let mut found = Vec::new();
    let bottom = page.height().saturating_sub(1);
    for row in 0..=page.height() {
        let cells = page.row(row).iter().zip(near.totals()).map(|(byte, total)| dark(u32::from(*byte), total));
        for ((column, length), dark) in lengths.iter_mut().enumerate().zip(cells.chain(iter::repeat(false))) {
            if dark {
                *length = length.saturating_add(1);
                continue;
            }
            if *length >= least {
                found.push(CellRun { row: column, from: row.saturating_sub(*length), until: row });
            }
            *length = 0;
        }
        near.enter(page.row(row.saturating_add(TONE_REACH).saturating_add(1).min(bottom)));
        near.leave(page.row(row.saturating_sub(TONE_REACH)));
    }
    found.sort_by_key(|run| [run.row, run.from]);
    found
}

pub(super) fn column_rules(page: &GreyPage) -> Vec<CellRun> {
    let least = floored(measure(page.height()) * RULE_SHARE).max(LEAST_RULE);
    let far = page.width().saturating_sub(PAGE_MARGIN);
    let printed = |rule: &Vec<CellRun>| {
        let lying = SpotBounds::of(rule);
        let inside = lying.top > PAGE_MARGIN && lying.bottom < far;
        lying.height() <= WIDEST_RULE && lying.width() >= least && inside
    };
    spots(&strokes(page, least)).into_iter().filter(printed).flatten().collect()
}

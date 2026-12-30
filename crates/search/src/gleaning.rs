use sift_index::best::Found;
use sift_store::failure::Failure;

use crate::phrases::{Quotes, checked, narrowed};
use crate::side_by_side::QuotedWords;

pub(crate) const FIRST_LOOK: usize = 128;

#[derive(Default)]
pub(crate) struct GleanedSoFar {
    passed: usize,
    stood: usize,
}

impl GleanedSoFar {
    pub(crate) const fn passed(&self) -> usize {
        self.passed
    }

    pub(crate) fn ahead(&self, owed: usize, failed: usize) -> usize {
        if self.passed == 0 {
            return FIRST_LOOK;
        }
        owed.saturating_mul(self.passed).div_ceil(self.stood.saturating_sub(failed).max(1))
    }

    pub(crate) const fn note(&mut self, passed: usize, stood: usize) {
        self.passed = self.passed.saturating_add(passed);
        self.stood = self.stood.saturating_add(stood);
    }
}

pub(crate) fn standing(quotes: &Quotes<'_>, words: &QuotedWords, near: &[Found]) -> Result<Vec<Found>, Failure> {
    narrowed(near, |rows| words.standing(quotes, rows))
}

pub(crate) fn gleaned(
    quotes: &Quotes<'_>,
    words: &QuotedWords,
    found: &[Found],
    most: usize,
) -> Result<Vec<Found>, Failure> {
    let (mut kept, mut so_far, mut rest) = (Vec::new(), GleanedSoFar::default(), found);
    while kept.len() < most && !rest.is_empty() {
        let owed = most.saturating_sub(kept.len());
        let (near, later) = rest.split_at(so_far.ahead(owed, 0).min(rest.len()));
        let held = checked(quotes, &standing(quotes, words, near)?, owed)?;
        so_far.note(near.len(), held.len());
        kept.extend(held);
        rest = later;
    }
    Ok(kept)
}

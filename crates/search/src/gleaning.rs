use sift_index::best::Found;
use sift_store::failure::Failure;

use crate::phrases::{Quotes, checked, narrowed};
use crate::side_by_side::QuotedWords;

const FIRST_LOOK: usize = 128;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Persistence {
    WhileLikely,
    ToTheEnd,
}

#[derive(Default)]
pub(crate) struct Gleaned {
    pub(crate) kept: Vec<Found>,
    pub(crate) passed: usize,
}

impl Gleaned {
    fn ahead(&self, most: usize) -> usize {
        let owed = most.saturating_sub(self.kept.len());
        owed.saturating_mul(self.passed).div_ceil(self.kept.len().max(1))
    }
}

pub(crate) fn gleaned(
    quotes: &Quotes<'_>,
    found: &[Found],
    most: usize,
    persistence: Persistence,
) -> Result<Gleaned, Failure> {
    let mut placed = quotes.query.required();
    placed.retain(|sides| sides.iter().any(|side| side.len() > 1));
    let words = QuotedWords::open(quotes, &placed)?;
    let unplaced = if placed.is_empty() { most.max(FIRST_LOOK) } else { usize::MAX };
    let mut gleaned = Gleaned::default();
    let mut ahead = FIRST_LOOK.min(found.len());
    while gleaned.kept.len() < most && gleaned.passed < found.len() {
        let rest = found.get(gleaned.passed..).unwrap_or_default();
        if persistence == Persistence::WhileLikely && ahead > unplaced.min(rest.len()) {
            break;
        }
        let near = rest.get(..ahead).unwrap_or(rest);
        let standing = narrowed(near, |rows| words.standing(quotes, &placed, rows))?;
        gleaned.kept.extend(checked(quotes, &standing, most.saturating_sub(gleaned.kept.len()))?);
        gleaned.passed = gleaned.passed.saturating_add(near.len());
        ahead = gleaned.ahead(most);
    }
    Ok(gleaned)
}

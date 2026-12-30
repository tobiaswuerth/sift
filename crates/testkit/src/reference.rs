use std::collections::BTreeMap;

use sift_core::rows::RowSet;
use sift_core::score::weighed;
use sift_index::best::{Found, Wanted};
use sift_index::lex::RANGE;

#[must_use]
pub fn exhaustive(wanted: &[Wanted], barred: &RowSet, most: usize) -> Vec<Found> {
    let mut rarest_first: Vec<&Wanted> = wanted.iter().collect();
    rarest_first.sort_by(|one, other| other.rarity.total_cmp(&one.rarity));
    let mut sums: BTreeMap<u32, f64> = BTreeMap::new();
    for term in rarest_first {
        for head in &term.list.heads {
            for hit in term.list.hits(head) {
                *sums.entry(head.range.saturating_mul(RANGE).saturating_add(u32::from(hit.offset))).or_insert(0.0) +=
                    weighed(term.rarity, hit.impact);
            }
        }
    }
    let live = sums.into_iter().filter(|(row, _)| !barred.contains(*row));
    let mut found: Vec<Found> = live.map(|(row, score)| Found { row, score }).collect();
    found.sort_by(|one, other| other.score.total_cmp(&one.score).then(one.row.cmp(&other.row)));
    found.truncate(most);
    found
}

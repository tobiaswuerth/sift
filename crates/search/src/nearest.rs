use std::collections::BTreeSet;
use std::iter::once;

const COMPARED_LETTERS: usize = 64;
const COMPARED_NAMES: usize = 5;
const WITHIN: usize = 1;

#[must_use]
pub fn distance(one: &str, other: &str) -> usize {
    let facing: Vec<char> = other.chars().take(COMPARED_LETTERS).collect();
    let mut above: Vec<usize> = (0..=facing.len()).collect();
    let mut before = Vec::new();
    let mut last = None;
    for (row, letter) in (1..).zip(one.chars().take(COMPARED_LETTERS)) {
        let mut line = Vec::with_capacity(above.len());
        line.push(row);
        let (mut left, mut prior) = (row, None);
        let corners = above.iter().zip(above.iter().skip(1));
        let swaps = once(usize::MAX).chain(before).chain(std::iter::repeat(usize::MAX));
        for ((opposite, (corner, up)), swap) in facing.iter().zip(corners).zip(swaps) {
            let changed = corner.saturating_add(usize::from(*opposite != letter));
            let crossed = last == Some(*opposite) && prior == Some(letter);
            let swapped = if crossed { swap.saturating_add(1) } else { usize::MAX };
            left = left.min(*up).saturating_add(1).min(changed).min(swapped);
            line.push(left);
            prior = Some(*opposite);
        }
        before = std::mem::replace(&mut above, line);
        last = Some(letter);
    }
    above.last().copied().unwrap_or_default()
}

fn apart(name: &str, wanted: &str) -> usize {
    if name.contains(wanted) { WITHIN } else { distance(name, wanted) }
}

pub(crate) fn nearest(known: &BTreeSet<String>, wanted: &[String], most: usize) -> Vec<String> {
    let compared: Vec<&String> = wanted.iter().take(COMPARED_NAMES).collect();
    let mut ranked: Vec<&String> = known.iter().collect();
    ranked.sort_by_cached_key(|name| compared.iter().map(|word| apart(name, word)).min());
    ranked.into_iter().take(most).cloned().collect()
}

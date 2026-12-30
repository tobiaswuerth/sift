use std::collections::{BTreeSet, HashMap};

use crate::num::thin;
use crate::word_places::{PlacedForm, WordPlace};
use crate::words::{fragments, placed_level, placed_terms, placed_unbroken};

const PLACES_BETWEEN_PARTS: u32 = 1;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CountedTerm {
    pub held: u32,
    pub places: BTreeSet<WordPlace>,
}

#[must_use]
pub fn counted_terms(parts: &[&str]) -> HashMap<String, CountedTerm> {
    let mut counted: HashMap<String, CountedTerm> = HashMap::new();
    let mut before = 0_u32;
    for part in parts {
        let words = fragments(part);
        for term in placed_terms(&words) {
            let known = counted.entry(term.text).or_default();
            known.held = known.held.saturating_add(1);
            known.places.extend(term.place.map(|place| place.behind(before)));
        }
        let respelled = placed_unbroken(&words).into_iter().chain(placed_level(&words)).flatten();
        for PlacedForm { form, place } in respelled {
            let known = counted.entry(form).or_default();
            if known.places.insert(place.behind(before)) {
                known.held = known.held.saturating_add(1);
            }
        }
        before = before.saturating_add(thin(words.len())).saturating_add(PLACES_BETWEEN_PARTS);
    }
    counted
}

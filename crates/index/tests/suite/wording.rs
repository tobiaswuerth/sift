use std::collections::BTreeMap;

use sift_index::wording::{Rated, Weighted, Wording};
use sift_testkit::seeded::Seeded;

const ROUNDS: usize = 200;
const LONG: usize = 300;

fn weighted(text: &str, impact: u8) -> Weighted {
    Weighted { text: text.to_owned(), impact }
}

fn listed(wording: &Wording) -> Vec<Weighted> {
    wording.rated().map(|Rated { text, impact }| weighted(text, impact)).collect()
}

fn drawn(seeded: &mut Seeded, most: u64) -> Vec<Weighted> {
    let odd = ["Ärger", "naïve", "日本語", "", "a", "zzz"];
    (0..seeded.below(most))
        .map(|_| {
            let pick = usize::try_from(seeded.below(9)).unwrap_or(0);
            let text = odd.get(pick).map_or_else(|| seeded.word().to_owned(), |word| (*word).to_owned());
            weighted(&text, u8::try_from(seeded.below(256)).unwrap_or(0))
        })
        .collect()
}

fn lowest(terms: &[Weighted]) -> BTreeMap<String, u8> {
    let mut model: BTreeMap<String, u8> = BTreeMap::new();
    for term in terms {
        let held = model.entry(term.text.clone()).or_insert(term.impact);
        *held = (*held).min(term.impact);
    }
    model
}

fn sorted(model: BTreeMap<String, u8>) -> Vec<Weighted> {
    model.into_iter().map(|(text, impact)| Weighted { text, impact }).collect()
}

#[test]
fn a_wording_lists_each_term_once_in_order_with_the_lowest_of_its_impacts() {
    let mut seeded = Seeded::new(7);
    for round in 0..ROUNDS {
        let terms = drawn(&mut seeded, 40);
        assert_eq!(listed(&Wording::of(terms.clone())), sorted(lowest(&terms)), "round {round}");
    }
}

#[test]
fn terms_added_to_a_wording_join_in_order_and_a_term_it_holds_keeps_its_impact() {
    let mut seeded = Seeded::new(11);
    for round in 0..ROUNDS {
        let (first, more) = (drawn(&mut seeded, 30), drawn(&mut seeded, 30));
        let mut model = lowest(&more);
        model.extend(lowest(&first));
        assert_eq!(listed(&Wording::of(first).with(more)), sorted(model), "round {round}");
    }
}

#[test]
fn a_wording_holds_two_bytes_beside_a_short_term_and_three_beside_a_long_one() {
    let long = "x".repeat(LONG);
    let held = |terms: Vec<Weighted>| Wording::of(terms).held();
    assert_eq!(held(Vec::new()), 0);
    assert_eq!(held(vec![weighted("ab", 3)]), 4);
    assert_eq!(held(vec![weighted("ab", 3), weighted("ab", 9), weighted("ferry", 1)]), 11);
    assert_eq!(held(vec![weighted(&long, 1)]), 303);
    assert_eq!(listed(&Wording::of(vec![weighted(&long, 1)])), [weighted(&long, 1)]);
}

#[test]
fn an_empty_wording_lists_nothing_and_takes_what_is_added() {
    assert_eq!(listed(&Wording::default()), []);
    assert_eq!(
        listed(&Wording::default().with(vec![weighted("b", 2), weighted("a", 1)])),
        [weighted("a", 1), weighted("b", 2)]
    );
}

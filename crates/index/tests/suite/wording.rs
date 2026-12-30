use std::collections::{BTreeMap, BTreeSet};

use sift_core::word_places::WordPlace;
use sift_index::wording::{Rated, Weighted, Wording};
use sift_testkit::seeded::Seeded;

const ROUNDS: usize = 200;
const LONG: usize = 300;

fn weighted(text: &str, impact: u8) -> Weighted {
    Weighted { text: text.to_owned(), impact, places: BTreeSet::new() }
}

fn listed(wording: &Wording) -> Vec<Weighted> {
    wording.rated().map(|Rated { text, impact, .. }| weighted(text, impact)).collect()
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
    model.into_iter().map(|(text, impact)| Weighted { text, impact, places: BTreeSet::new() }).collect()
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
fn a_wording_of_no_term_lists_nothing() {
    assert_eq!(listed(&Wording::default()), []);
    assert_eq!(Wording::of(Vec::new()), Wording::default());
}

const MOST_PLACES: u64 = 40;
const EDGES: [u32; 8] = [0, 1, 63, 64, 127, 128, 8192, u32::MAX];

fn placed(text: &str, places: &[WordPlace]) -> Weighted {
    Weighted { places: places.iter().copied().collect(), ..weighted(text, 1) }
}

fn read_back(wording: &Wording) -> Vec<Weighted> {
    let rated = wording.rated();
    rated
        .map(|Rated { text, impact, places }| Weighted { text: text.to_owned(), impact, places: places.collect() })
        .collect()
}

fn in_order(wording: &Wording) -> Vec<Vec<WordPlace>> {
    wording.rated().map(|term| term.places.collect()).collect()
}

fn word_place(seeded: &mut Seeded) -> WordPlace {
    let near = u32::try_from(seeded.below(200)).unwrap_or(0);
    let edge = usize::try_from(seeded.below(24)).ok().and_then(|pick| EDGES.get(pick));
    let wide = u32::try_from(seeded.below(300)).unwrap_or(0).saturating_add(1);
    let span = if seeded.below(4) == 0 { wide } else { 1 };
    WordPlace { start: edge.copied().unwrap_or(near), span }
}

fn placed_terms(seeded: &mut Seeded) -> Vec<Weighted> {
    let mut terms = BTreeMap::new();
    for term in drawn(seeded, 12) {
        let most = if seeded.below(3) == 0 { 2 } else { MOST_PLACES };
        let places = (0..seeded.below(most)).map(|_| word_place(seeded)).collect();
        terms.insert(term.text.clone(), Weighted { places, ..term });
    }
    terms.into_values().collect()
}

#[test]
fn a_wording_reads_back_the_places_it_packed_in_ascending_order() {
    let mut seeded = Seeded::new(19);
    for round in 0..ROUNDS {
        let terms = placed_terms(&mut seeded);
        let wording = Wording::of(terms.clone());
        assert_eq!(read_back(&wording), terms, "round {round}");
        let ascending: Vec<Vec<WordPlace>> = terms.iter().map(|term| term.places.iter().copied().collect()).collect();
        assert_eq!(in_order(&wording), ascending, "round {round}");
    }
}

#[test]
fn places_on_both_sides_of_a_bytes_edge_and_of_several_spans_are_read_back() {
    let at = |start, span| WordPlace { start, span };
    let terms = [
        placed("exam", &[at(0, 1), at(0, 2), at(63, 1), at(127, 1), at(191, 3)]),
        placed("far", &[at(64, 1), at(u32::MAX, u32::MAX)]),
        placed("piece", &[]),
    ];
    assert_eq!(read_back(&Wording::of(terms.to_vec())), terms);
}

#[test]
fn a_place_costs_one_byte_until_it_stands_64_words_behind_the_one_before() {
    let held = |places: &[WordPlace]| Wording::of(vec![placed("ab", places)]).held();
    let at = |start| WordPlace { start, span: 1 };
    assert_eq!(held(&[at(0)]), 6);
    assert_eq!(held(&[at(63)]), 6);
    assert_eq!(held(&[at(64)]), 7);
    assert_eq!(held(&[at(63), at(126)]), 7);
    assert_eq!(held(&[at(63), at(127)]), 8);
    assert_eq!(held(&[WordPlace { start: 0, span: 2 }]), 7);
}

#[test]
fn a_term_of_under_64_bytes_without_places_takes_no_byte_for_them() {
    let held = |term: &str| Wording::of(vec![placed(term, &[])]).held();
    assert_eq!(held("ab"), 4);
    assert_eq!(held(&"x".repeat(63)), 65);
    assert_eq!(held(&"x".repeat(64)), 67);
}

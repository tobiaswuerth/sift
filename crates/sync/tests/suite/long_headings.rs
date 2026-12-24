use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, titled};
use sift_core::passages::Policy;
use sift_core::text::Converted;
use sift_sync::convert::drafted;

const WORDS: usize = 20_000;

fn long_line() -> String {
    (0..WORDS).map(|number| format!("w{number}")).collect::<Vec<_>>().join(" ")
}

fn indexed(converted: Converted) -> Vec<usize> {
    let hash = ContentHash::of(converted.text().as_bytes());
    let derived = drafted(hash, converted, &[], Policy::STANDARD);
    derived.cuts.iter().map(|cut| cut.terms.rated().count()).collect()
}

#[test]
fn the_words_indexed_for_a_heading_without_end_grow_with_the_file_and_not_with_its_passages() {
    let line = long_line();
    for converted in [markdown(&format!("# {line}\n\nthe sea")), titled(&line, "the sea")] {
        let terms = indexed(converted);
        assert!(terms.len() > 50, "{} passages", terms.len());
        let most = terms.iter().copied().max().unwrap_or_default();
        assert!(most < 1_500, "{most} terms with one passage");
        let all: usize = terms.iter().sum();
        assert!(all < 4 * WORDS, "{all} terms for {WORDS} words");
    }
}

fn last_terms(heading: &str) -> Vec<String> {
    let converted = markdown(&format!("# {heading}\n\n{}", "tide ".repeat(900)));
    let derived = drafted(ContentHash::of(b"tide"), converted, &[], Policy::STANDARD);
    let last = derived.cuts.last();
    last.map_or_else(Vec::new, |cut| cut.terms.rated().map(|term| term.text.to_owned()).collect())
}

#[test]
fn a_heading_cut_short_lends_its_passages_no_part_of_a_word() {
    assert_eq!(last_terms(&format!("{} committee", "moor ".repeat(39))), ["moor", "tide"]);
    assert_eq!(last_terms(&"k".repeat(1_000)), ["tide"]);
}

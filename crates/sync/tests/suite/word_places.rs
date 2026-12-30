use sift_core::hash::ContentHash;
use sift_core::markup::markdown;
use sift_core::passages::Policy;
use sift_index::segment::Derived;
use sift_index::wording::Rated;
use sift_sync::convert::drafted;

const NOTE: &str = "# Harbor Rules\n\n## Night Mooring\n\nquay wharf pier dock berth\n\nferry exam-\nple ferry\n";

fn cut(note: &str) -> Derived {
    let short = Policy::new(5, 10).unwrap_or(Policy::STANDARD);
    drafted(ContentHash::of(note.as_bytes()), markdown(note), &[], short)
}

fn listed(derived: &Derived) -> Vec<Vec<String>> {
    let listed = derived.cuts.iter().map(|cut| {
        let rated = cut.terms.rated();
        let mut listed: Vec<String> = rated
            .flat_map(|Rated { text, places, .. }| {
                places.map(move |place| format!("{:02} {}+{text}", place.start, place.span))
            })
            .collect();
        listed.sort_unstable();
        listed
    });
    listed.collect()
}

#[test]
fn a_passage_under_two_headings_places_their_words_behind_its_own_after_a_gap() {
    let wanted = [
        "00 1+ferry",
        "01 1+exam",
        "01 2+example",
        "02 1+ple",
        "03 1+ferry",
        "05 1+harbor",
        "06 1+rules",
        "07 1+night",
        "08 1+mooring",
    ];
    assert_eq!(listed(&cut(NOTE)).get(1).cloned().unwrap_or_default(), wanted);
}

#[test]
fn the_same_text_cut_twice_has_the_same_places() {
    let first = cut(NOTE);
    let again = cut(NOTE);
    assert_eq!(listed(&first), listed(&again));
    assert!(first.cuts.iter().map(|cut| &cut.terms).eq(again.cuts.iter().map(|cut| &cut.terms)));
    assert_eq!(listed(&first).concat().len(), 20);
}

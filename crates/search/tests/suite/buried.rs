use std::sync::Arc;
use std::time::Duration;

use sift_core::passages::Policy;
use sift_core::time::Deadline;
use sift_encode::Encoder;
use sift_search::answer::{Learned, Missing, Refusal, Request};
use sift_search::fields::fields;
use sift_search::search;
use sift_sync::{Plan, sync};
use sift_testkit::encoder::Fake;
use sift_testkit::kit::Kit;
use sift_testkit::meaning::{encode, meant};
use sift_testkit::tree::Tree;

use crate::reading::io;

type Tested = Result<(), Box<dyn std::error::Error>>;

const EVERY: Duration = Duration::from_secs(60);

pub(crate) fn one_segment(kit: &Kit) -> Tested {
    one_segment_of(kit, 100)
}

pub(crate) fn one_segment_of(kit: &Kit, segment_rows: usize) -> Tested {
    let plan = Plan {
        policy: Policy::STANDARD,
        segment_rows,
        segment_bytes: u64::MAX,
        every: Duration::from_secs(600),
        rooms: [2, 1, 1, 1, 1, 1],
        source: "tree".to_owned(),
        converter: None,
        encoder: None,
        dimensions: None,
    };
    sync(&kit.pool, &kit.collection, Arc::<Tree>::clone(&kit.tree), plan)?;
    Ok(())
}

pub(crate) fn buried(kit: &Kit, gone: &[&str]) -> Tested {
    for number in 0..20 {
        kit.tree.put(&format!("f{number:02}.txt"), &format!("common filler number{number}"));
    }
    one_segment(kit)?;
    for path in gone {
        kit.tree.remove(path);
    }
    one_segment(kit)?;
    let dead: u32 = kit.collection.snapshot().parts().iter().map(|part| part.dead.count()).sum();
    assert_eq!(usize::try_from(dead)?, gone.len());
    Ok(())
}

#[test]
fn a_word_that_only_removed_documents_held_is_absent_and_is_not_offered_as_the_nearest() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("gone.txt", "zanzibar common");
    kit.tree.put("held.txt", "zanzibars common");
    buried(&kit, &["gone.txt"])?;
    let nearest = Some("zanzibars".to_owned());
    let removed = kit.search("zanzibar", 4_000)?;
    assert_eq!(removed.absent, [Missing { word: "zanzibar".to_owned(), nearest: nearest.clone() }]);
    let mistyped = kit.search("zanzibax", 4_000)?;
    assert_eq!(mistyped.absent, [Missing { word: "zanzibax".to_owned(), nearest }]);
    let held = kit.search("common", 4_000)?;
    assert_eq!((held.hits.len(), held.absent), (21, Vec::new()));
    Ok(())
}

#[test]
fn a_beginning_that_only_removed_words_share_is_absent_and_takes_no_place_among_the_words_searched() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("gone.txt", "zanzibar common");
    buried(&kit, &["gone.txt"])?;
    let removed = kit.search("zanz*", 4_000)?;
    assert_eq!(removed.absent, [Missing { word: "zanz*".to_owned(), nearest: None }]);
    Ok(())
}

fn letters(number: usize) -> String {
    let mut names = ('a'..='z').flat_map(|first| ('a'..='z').map(move |second| format!("tok{first}{second}")));
    names.nth(number).unwrap_or_default()
}

#[test]
fn sixty_four_words_that_are_left_of_a_beginning_are_all_searched_without_a_note() -> Tested {
    let kit = Kit::new()?;
    for number in 0..65 {
        kit.tree.put(&format!("w{number:02}.txt"), &format!("about {}", letters(number)));
    }
    buried(&kit, &["w00.txt"])?;
    let answer = kit.search("tok*", 1_000_000)?;
    assert_eq!((answer.hits.len(), answer.partial), (64, None));
    Ok(())
}

#[test]
fn passages_without_a_vector_are_told_though_removed_ones_had_vectors() -> Tested {
    let kit = Kit::new()?;
    for number in 0..40 {
        kit.tree.put(&format!("a{number}.txt"), &format!("ferry alpha{number}"));
    }
    one_segment(&kit)?;
    let encoder: Arc<dyn Encoder> = Arc::new(Fake::new("model"));
    encode(&kit, &encoder, EVERY)?;
    for number in 0..4 {
        kit.tree.remove(&format!("a{number}.txt"));
        kit.tree.put(&format!("b{number}.txt"), &format!("ferry beta{number}"));
    }
    one_segment(&kit)?;
    let snapshot = kit.collection.snapshot();
    let shape: Vec<(u32, u32, bool)> = snapshot
        .parts()
        .iter()
        .map(|part| (part.opened.rows.count(), part.dead.count(), part.vectors.is_empty()))
        .collect();
    assert_eq!(shape, [(40, 4, false), (4, 0, true)]);
    let answer = meant(&kit, "ferry", 100_000, Some(&encoder))?;
    assert_eq!(answer.partial.as_deref(), Some("meaning covers 90% of passages"));
    Ok(())
}

pub(crate) fn fielded() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("gone.md", "---\nauthor: Ann\ncolour: red\nyear: 1999\n---\ncommon gull");
    kit.tree.put("held.md", "---\nauthor: Ben\nyear: 2020\n---\ncommon tern");
    buried(&kit, &["gone.md"])?;
    Ok(kit)
}

#[test]
fn a_filter_on_a_field_that_only_removed_documents_held_is_refused() -> Tested {
    let kit = fielded()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let asked = |filter: &str| {
        let request = Request { filter: Some(filter.to_owned()), ..Request::one("common", 4_000) };
        search(&kit.pool, &kit.scopes(), &request, deadline, &Learned::default())
    };
    let told = "no searched collection holds the field `colour` the filter names; they hold: author, year";
    assert_eq!(asked("colour = red").err(), Some(Refusal::Request(told.to_owned())));
    assert_eq!(asked("author")?.hits.len(), 1);
    Ok(())
}

#[test]
fn a_listing_of_fields_leaves_out_what_only_removed_documents_held() -> Tested {
    let kit = fielded()?;
    let listing = fields(&kit.collection.snapshot(), io(&kit), usize::MAX)?;
    let told: Vec<(&str, &[String], u64)> =
        listing.fields.iter().map(|field| (field.name.as_str(), field.common.as_slice(), field.values)).collect();
    assert_eq!(told, [("author", &["ben".to_owned()][..], 1), ("year", &["2020".to_owned()][..], 1)]);
    Ok(())
}

struct Aged {
    kinds: Vec<String>,
    names: Vec<String>,
    note: Option<String>,
}

fn aged(sections: usize, dead: u32) -> Result<Aged, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    let texts = |count: usize| "# gull\n\nfeather\n\n".repeat(count);
    kit.tree.put("gone.md", &format!("---\ncolour: red\nkind: old\n---\n{}", texts(sections)));
    kit.tree.put("held.md", &format!("---\nkind: new\n---\n{}", texts(5_500)));
    kit.tree.put("rare.md", "---\nkind: rare\n---\ntern");
    one_segment_of(&kit, 20_000)?;
    kit.tree.remove("gone.md");
    one_segment_of(&kit, 20_000)?;
    let snapshot = kit.collection.snapshot();
    assert_eq!(snapshot.parts().iter().map(|part| part.dead.count()).collect::<Vec<_>>(), [dead]);
    let listing = fields(&snapshot, io(&kit), usize::MAX)?;
    let kinds = listing.fields.iter().filter(|field| field.name == "kind").flat_map(|field| field.common.clone());
    let names = listing.fields.iter().map(|field| field.name.clone()).collect();
    Ok(Aged { kinds: kinds.collect(), names, note: listing.note })
}

#[test]
fn the_values_of_1024_removed_passages_are_taken_off_a_listing() -> Tested {
    let Aged { kinds, names, note } = aged(1_023, 1_024)?;
    assert_eq!((kinds, names, note), (vec!["new".to_owned(), "rare".to_owned()], vec!["kind".to_owned()], None));
    Ok(())
}

#[test]
fn past_1024_removed_passages_a_listing_hides_no_value_that_lives_and_says_what_it_may_still_count() -> Tested {
    let Aged { kinds, names, note } = aged(1_024, 1_025)?;
    assert_eq!(kinds, ["new", "old", "rare"]);
    assert_eq!(names, ["kind"]);
    let told = "values of documents removed since the last merge may still be counted";
    assert_eq!(note.as_deref(), Some(told));
    Ok(())
}

#[test]
fn a_value_that_a_removed_document_names_more_than_once_is_taken_off_once() -> Tested {
    let kit = Kit::new()?;
    kit.tree.put("gone.md", "---\ntags: [ML, ml, ml]\n---\ncommon gull");
    kit.tree.put("held.md", "---\ntags: [nlp, ml]\n---\ncommon tern");
    buried(&kit, &["gone.md"])?;
    let listing = fields(&kit.collection.snapshot(), io(&kit), usize::MAX)?;
    let told: Vec<&[String]> = listing.fields.iter().map(|field| field.common.as_slice()).collect();
    assert_eq!(told, [&["ml".to_owned(), "nlp".to_owned()][..]]);
    Ok(())
}

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::num::wide;
use sift_core::passages::Policy;
use sift_core::text::Block;
use sift_index::segment::{Cut, Derived, built};
use sift_index::vectors::shortened;
use sift_store::manifest::Conversion;
use sift_testkit::kit::drafted;

use crate::rig::{Rig, Tested, derive};

const TEXT: &str = "ferry harbor\nwharf";

fn draft(fields: &[FieldValue]) -> Derived {
    drafted(ContentHash::of(TEXT.as_bytes()), plain(TEXT), fields, Policy::STANDARD)
}

#[test]
fn a_draft_holds_its_text_its_lines_its_blocks_its_cuts_their_terms_and_its_fields() {
    let field = |name: &str, value: &str| FieldValue { name: name.to_owned(), value: value.to_owned() };
    let bare = draft(&[]);
    let terms: u64 = bare.cuts.iter().map(|cut| cut.terms.held()).sum();
    let sizes = [
        size_of::<Derived>(),
        TEXT.len(),
        2 * size_of::<u32>(),
        size_of::<Block>(),
        bare.cuts.len() * size_of::<Cut>(),
    ];
    assert!(terms > 15, "three words and their weights: {terms}");
    assert_eq!(bare.held(), sizes.into_iter().map(wide).sum::<u64>() + terms);
    let named = draft(&[field("place", "pier"), field("to", "")]);
    assert_eq!(named.held() - bare.held(), wide(2 * size_of::<FieldValue>() + 11));
}

#[test]
fn a_segment_names_every_conversion_its_texts_came_from_once_and_in_order() -> Tested {
    let made = |name: &str, version: u64| Some(Conversion { name: name.to_owned(), version });
    let from = [made("web", 3), None, made("mail", 9), made("web", 3), made("mail", 2)];
    let texts = ["one", "two", "three", "four", "five"];
    let drafts = texts.iter().zip(from).map(|(text, convert)| Derived { convert, ..derive(text) }).collect();
    let collection = Rig::new().collection()?;
    let converts = built(&collection, collection.fresh(), drafts)?.converts;
    assert_eq!(converts.into_iter().map(Some).collect::<Vec<_>>(), [made("mail", 2), made("mail", 9), made("web", 3)]);
    let plain = built(&collection, collection.fresh(), vec![derive("six")])?;
    assert_eq!(plain.converts, []);
    Ok(())
}

#[test]
fn a_shortened_vector_keeps_its_first_values_at_a_length_of_one() {
    assert_eq!(shortened(&[3.0, 4.0, 9.0], 2), [0.6, 0.8]);
    assert_eq!(shortened(&[0.0, -5.0], 7), [0.0, -1.0]);
    assert_eq!(shortened(&[0.0, 0.0, 1.0], 2), [0.0, 0.0]);
}

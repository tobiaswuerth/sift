use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::num::{far, thin};
use sift_core::passages::Policy;
use sift_core::place::Place;
use sift_core::rows::RowSet;
use sift_core::text::{Block, Converted, Kind};
use sift_index::collection::Collection;
use sift_index::merge::{Target, merged};
use sift_index::segment::{Derived, built};
use sift_index::snapshot::Part;
use sift_store::manifest::{Manifest, lex_name, text_name};
use sift_testkit::kit::drafted;
use sift_testkit::seeded::Seeded;

use crate::rig::{LEX_TAGS, Rig, TEXT_TAGS, Tested};

const NEARLY_A_FRAME: usize = (64 << 10) - 3;
const PARTS: usize = 3;

#[derive(Clone)]
struct Document {
    converted: Converted,
    fields: Vec<FieldValue>,
}

struct Stock {
    documents: Vec<Document>,
    gone: BTreeSet<ContentHash>,
    policy: Policy,
}

fn field(name: &str, value: u64) -> FieldValue {
    FieldValue { name: name.to_owned(), value: value.to_string() }
}

fn paged(seeded: &mut Seeded) -> Converted {
    let text = (0..4).map(|_| seeded.words(20)).collect::<Vec<_>>().join("\n");
    let block = |line: u32, marked: bool| Block {
        kind: Kind::Paragraph,
        first_line: line,
        last_line: line,
        place: Some(Place::Page(line)),
        marked,
    };
    plain(&text).blocked((1..=4).map(|line| block(line, seeded.below(2) == 0)).collect())
}

fn document(seeded: &mut Seeded, number: u64) -> Document {
    let converted = match seeded.below(7) {
        0 => plain(""),
        1 => plain("\n\n"),
        2 => plain(&format!("{}\n\n", "x".repeat(NEARLY_A_FRAME.saturating_add(far(seeded.below(6)))))),
        3 => markdown(&seeded.note(12)),
        4 => paged(seeded),
        _ => markdown(&format!("# Note {number}\n\n{}\n", seeded.note(2))),
    };
    let named = number == 0 || seeded.below(2) == 0;
    let fields = if named { vec![field("kind", number % 3), field("year", seeded.below(4))] } else { Vec::new() };
    Document { converted, fields }
}

fn hash(number: usize) -> ContentHash {
    ContentHash::of(format!("document {number}").as_bytes())
}

fn derived(number: usize, document: &Document, policy: Policy) -> Derived {
    drafted(hash(number), document.converted.clone(), &document.fields, policy)
}

fn without(
    part: &Part,
    collection: &Collection,
    gone: &BTreeSet<ContentHash>,
) -> Result<Part, Box<dyn std::error::Error>> {
    let mut dead = RowSet::empty(part.opened.rows.count());
    for row in 0..dead.rows() {
        if part.opened.document(collection.working(), row)?.is_some_and(|held| gone.contains(&held)) {
            dead.insert(row);
        }
    }
    Ok(Part { dead: Arc::new(dead), ..part.clone() })
}

fn drawn(seed: u64) -> Stock {
    let mut seeded = Seeded::new(seed);
    let documents: Vec<Document> = (0..24).map(|number| document(&mut seeded, number)).collect();
    let gone = (0..documents.len()).filter(|_| seeded.below(4) == 0).map(hash).collect();
    Stock { documents, gone, policy: Policy::STANDARD }
}

fn assert_merges_as_built_anew(stock: &Stock) -> Tested {
    let Stock { documents, gone, policy } = stock;
    let numbered: Vec<(usize, &Document)> = documents.iter().enumerate().collect();
    let rig = Rig::new();
    let collection = rig.collection()?;
    let mut segments = Vec::new();
    for some in numbered.chunks(documents.len().div_ceil(PARTS)) {
        let drafts = some.iter().map(|(number, document)| derived(*number, document, *policy)).collect();
        segments.push(built(&collection, collection.fresh(), drafts)?);
    }
    let published = collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    let parts = published.parts().iter().map(|part| without(part, &collection, gone)).collect::<Result<Vec<_>, _>>()?;
    let rested: BTreeSet<ContentHash> = (0..documents.len()).map(hash).filter(|held| !gone.contains(held)).collect();
    let target = Target { segment: collection.fresh(), vectors: collection.fresh() };
    let done = merged(&collection, &parts.iter().collect::<Vec<&Part>>(), target, &rested)?;
    let living = numbered.iter().filter(|(number, _)| !gone.contains(&hash(*number)));
    let anew = built(
        &collection,
        collection.fresh(),
        living.map(|(number, document)| derived(*number, document, *policy)).collect(),
    )?;
    let sections = |id: u64| {
        let place = |name: String| collection.folder().join(name).to_string_lossy().into_owned();
        Ok::<_, Box<dyn std::error::Error>>([
            rig.sections(&place(text_name(id)), &TEXT_TAGS)?,
            rig.sections(&place(lex_name(id)), &LEX_TAGS)?,
        ])
    };
    let (by_merge, by_build) = (sections(done.segment.id)?, sections(anew.id)?);
    let differing: Vec<&String> = by_merge
        .iter()
        .flatten()
        .zip(by_build.iter().flatten())
        .filter(|(one, other)| one != other)
        .map(|(one, _)| &one.0)
        .collect();
    assert_eq!(differing, Vec::<&String>::new());
    assert_eq!((done.segment.text, done.segment.lex, done.segment.rows), (anew.text, anew.lex, anew.rows),);
    assert_eq!(done.contents, thin(rested.len()));
    Ok(())
}

#[test]
fn a_merge_writes_the_very_files_a_fresh_build_of_the_living_documents_writes() -> Tested {
    assert_merges_as_built_anew(&drawn(0))
}

#[test]
fn a_merge_of_other_documents_writes_the_very_files_a_fresh_build_writes() -> Tested {
    assert_merges_as_built_anew(&drawn(1))
}

#[test]
fn a_merge_of_more_rows_than_it_reads_at_once_leaves_out_the_dead_ones_among_the_later() -> Tested {
    let words = |count: usize, word: &str| Document { converted: plain(&word.repeat(count)), fields: Vec::new() };
    let few = ["third ", "fourth ", "fifth ", "sixth "].map(|word| words(2, word));
    let documents = [words(3, "gone "), words(8_200, "first "), words(3, "second ")].into_iter().chain(few).collect();
    let policy = Policy::new(1, 1).ok_or("a policy")?;
    assert_merges_as_built_anew(&Stock { documents, gone: BTreeSet::from([hash(0), hash(2)]), policy })
}

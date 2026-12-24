use std::collections::BTreeSet;
use std::path::Path;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::collection::Collection;
use sift_index::merge::{Kept, Target, merged};
use sift_index::segment::built;
use sift_index::snapshot::Part;
use sift_index::texts::Texts;
use sift_store::catalog::{Entry, State};
use sift_store::failure::Failure;
use sift_store::manifest::{Layered, Manifest, Segment, catalog_name, text_name};
use sift_testkit::catalogs::encoded;
use sift_testkit::kit::drafted;

use crate::outliving::buried;
use crate::rig::{FOLDER, Rig, Tested};

const COPIED: &[u8] = b"a picture without a word";

type Turns = Vec<(ContentHash, String)>;

fn told(collection: &Collection, content: ContentHash, text: &str, turn: &str) -> Result<Segment, Failure> {
    let fields = [FieldValue { name: "turn".to_owned(), value: turn.to_owned() }];
    built(collection, collection.fresh(), vec![drafted(content, plain(text), &fields, Policy::STANDARD)])
}

fn wordless(collection: &Collection, content: ContentHash, turn: &str) -> Result<Segment, Failure> {
    told(collection, content, "", turn)
}

fn turns(rig: &Rig, segment: u64) -> Result<Turns, Box<dyn std::error::Error>> {
    let texts = Texts::open(rig.io(), &Path::new(FOLDER).join(text_name(segment)))?;
    let mut held = Vec::new();
    for number in 0..texts.hashes().count() {
        let content = texts.content(rig.io(), number)?.ok_or("a content")?;
        let turn = texts.fields(rig.io(), &content)?.pop().map(|field| field.value);
        held.push((content.hash, turn.ok_or("a turn")?));
    }
    Ok(held)
}

fn listed(collection: &Collection, contents: &[ContentHash]) -> Result<Vec<Layered>, Box<dyn std::error::Error>> {
    let entries = contents.iter().enumerate().map(|(number, content)| Entry {
        path: format!("d{number}.png"),
        state: State::Held { size: 1, changed: 1, content: Some(*content) },
    });
    let id = collection.fresh();
    let imprint = collection.files().place(&catalog_name(id), &encoded(&entries.collect::<Vec<_>>())?)?;
    Ok(vec![Layered { id, imprint }])
}

#[test]
fn a_merge_keeps_the_newest_of_equal_texts_without_a_passage() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (copied, other) = (ContentHash::of(COPIED), ContentHash::of(b"another"));
    let stored = [(copied, "first"), (other, "only"), (copied, "second"), (copied, "third")];
    let segments = stored.iter().map(|(content, turn)| wordless(&collection, *content, turn));
    let segments = segments.collect::<Result<Vec<Segment>, Failure>>()?;
    let catalogs = listed(&collection, &[copied, other])?;
    let snapshot = collection.turn().publish(Manifest { segments, catalogs, ..Manifest::default() })?;
    let into = Target { segment: collection.fresh(), vectors: collection.fresh() };
    let done = merged(&collection, &snapshot.parts().iter().collect::<Vec<&Part>>(), into, &BTreeSet::new())?;
    assert_eq!(turns(&rig, into.segment)?, [(other, "only".to_owned()), (copied, "third".to_owned())]);
    assert_eq!(done.kept.iter().flat_map(Kept::bare).count(), 0, "a copy left out is still held");
    Ok(())
}

#[test]
fn a_text_without_a_passage_outlives_a_newer_one_whose_passages_are_all_dead() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let copied = ContentHash::of(COPIED);
    let segments = vec![wordless(&collection, copied, "first")?, told(&collection, copied, "a ferry", "second")?];
    let catalogs = listed(&collection, &[copied])?;
    let snapshot = collection.turn().publish(Manifest { segments, catalogs, ..Manifest::default() })?;
    let parts = snapshot.parts().iter().map(|part| buried(rig.io(), part, &[])).collect::<Result<Vec<Part>, _>>()?;
    let into = Target { segment: collection.fresh(), vectors: collection.fresh() };
    merged(&collection, &parts.iter().collect::<Vec<&Part>>(), into, &BTreeSet::new())?;
    assert_eq!(turns(&rig, into.segment)?, [(copied, "first".to_owned())]);
    Ok(())
}

#[test]
fn a_merge_keeps_every_text_without_a_passage_while_the_store_lacks_a_part_it_lost() -> Tested {
    for (lacking, contents) in [(true, 2), (false, 0)] {
        let rig = Rig::new();
        let collection = rig.collection()?;
        let held = [ContentHash::of(b"one"), ContentHash::of(b"two")];
        let segments = held.iter().map(|content| wordless(&collection, *content, "one"));
        let segments = segments.collect::<Result<Vec<Segment>, Failure>>()?;
        let snapshot = collection.turn().publish(Manifest { segments, lacking, ..Manifest::default() })?;
        let into = Target { segment: collection.fresh(), vectors: collection.fresh() };
        let done = merged(&collection, &snapshot.parts().iter().collect::<Vec<&Part>>(), into, &BTreeSet::new())?;
        assert_eq!(done.contents, contents, "lacking: {lacking}");
    }
    Ok(())
}

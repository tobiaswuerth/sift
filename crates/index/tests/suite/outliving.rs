use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::markdown;
use sift_core::num::thin;
use sift_core::passages::Policy;
use sift_core::rows::RowSet;
use sift_index::merge::{Target, merged};
use sift_index::rows::{Keyed, Span};
use sift_index::segment::built;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::texts::Texts;
use sift_index::words::{Posting, Words};
use sift_store::catalog::{Entry, State};
use sift_store::files::Io;
use sift_store::manifest::{Layered, Manifest, catalog_name, lex_name, text_name};
use sift_testkit::catalogs::encoded;
use sift_testkit::kit::drafted;
use sift_testkit::seeded::{Seeded, VOCABULARY};

use crate::rig::{FOLDER, Rig, Tested};

const SEEDS: u64 = 16;
const SEGMENTS: usize = 3;
const TEXTS: usize = 7;

struct Written {
    text: String,
    held: bool,
}

struct Outliving {
    keyed: Vec<Keyed>,
    contents: Vec<Kept>,
    postings: Vec<Vec<Posting>>,
    dead_before_live: usize,
}

#[derive(Debug, PartialEq, Eq)]
struct Kept {
    hash: ContentHash,
    lines: Vec<String>,
    fields: Vec<FieldValue>,
}

fn written(seeded: &mut Seeded, number: usize) -> Written {
    let blank = seeded.below(4) == 0;
    let sections = seeded.below(3).saturating_add(1);
    let text = if blank { "\n".repeat(number.saturating_add(1)) } else { seeded.note(sections) };
    Written { text, held: seeded.below(2) == 0 }
}

fn published(rig: &Rig, all: &[Written]) -> Result<Arc<Snapshot>, Box<dyn std::error::Error>> {
    let collection = rig.collection()?;
    let mut segments = Vec::new();
    for texts in all.chunks(TEXTS) {
        let drafts = texts.iter().map(|one| {
            let fields = [FieldValue { name: "kind".to_owned(), value: one.text.len().to_string() }];
            drafted(ContentHash::of(one.text.as_bytes()), markdown(&one.text), &fields, Policy::STANDARD)
        });
        segments.push(built(&collection, collection.fresh(), drafts.collect())?);
    }
    let held = all.iter().enumerate().filter(|(_, one)| one.held).map(|(number, one)| Entry {
        path: format!("d{number:03}.md"),
        state: State::Entered { size: 1, changed: 1, content: Some(ContentHash::of(one.text.as_bytes())) },
    });
    let id = collection.fresh();
    let imprint = collection.files().place(&catalog_name(id), &encoded(&held.collect::<Vec<_>>())?)?;
    let catalogs = vec![Layered { id, imprint }];
    Ok(collection.turn().publish(Manifest { segments, catalogs, ..Manifest::default() })?)
}

fn kept(io: Io<'_>, texts: &Texts, number: u32) -> Result<Kept, Box<dyn std::error::Error>> {
    let content = texts.content(io, number)?.ok_or("a content")?;
    Ok(Kept {
        hash: content.hash,
        lines: texts.lines(io, number, 1, content.lines)?,
        fields: texts.fields(io, &content)?,
    })
}

fn postings(io: Io<'_>, words: &Words, word: &str) -> Result<Vec<Posting>, sift_store::failure::Failure> {
    Ok(words.list(io, word)?.map_or_else(Vec::new, |list| list.postings().collect()))
}

fn outliving(io: Io<'_>, parts: &[Part], live: &[ContentHash]) -> Result<Outliving, Box<dyn std::error::Error>> {
    let postings_of = vec![Vec::new(); VOCABULARY.len()];
    let mut all = Outliving { keyed: Vec::new(), contents: Vec::new(), postings: postings_of, dead_before_live: 0 };
    for part in parts {
        let (texts, rows) = (&part.opened.texts, &part.opened.rows);
        let mut now = vec![None; usize::try_from(rows.count())?];
        let mut died = false;
        for number in 0..texts.hashes().count() {
            let old = kept(io, texts, number)?;
            let own = rows.rows_of(io, number)?;
            if !live.contains(&old.hash) {
                died |= !own.is_empty();
                continue;
            }
            all.dead_before_live = all.dead_before_live.saturating_add(usize::from(died && !own.is_empty()));
            for (row, keyed) in own.clone().zip(rows.keyed(io, own)?) {
                *now.get_mut(usize::try_from(row)?).ok_or("a row")? = Some(thin(all.keyed.len()));
                let span = Span { content: thin(all.contents.len()), ..keyed.span };
                all.keyed.push(Keyed { span, ..keyed });
            }
            all.contents.push(old);
        }
        for (word, moved) in VOCABULARY.iter().zip(&mut all.postings) {
            for posting in postings(io, &part.opened.words, word)? {
                let row = now.get(usize::try_from(posting.row)?).copied().flatten();
                moved.extend(row.map(|row| Posting { row, ..posting }));
            }
        }
    }
    Ok(all)
}

pub(crate) fn buried(io: Io<'_>, part: &Part, live: &[ContentHash]) -> Result<Part, Box<dyn std::error::Error>> {
    let mut dead = RowSet::empty(part.opened.rows.count());
    for number in 0..part.opened.texts.hashes().count() {
        let hash = part.opened.texts.content(io, number)?.ok_or("a content")?.hash;
        if !live.contains(&hash) {
            part.opened.rows.rows_of(io, number)?.for_each(|row| dead.insert(row));
        }
    }
    Ok(Part { dead: Arc::new(dead), ..part.clone() })
}

fn assert_merged(rig: &Rig, parts: &[Part], expected: &Outliving, seed: u64) -> Tested {
    let (io, collection) = (rig.io(), rig.collection()?);
    let into = Target { segment: collection.fresh(), vectors: collection.fresh() };
    let done = merged(&collection, &parts.iter().collect::<Vec<_>>(), into, &BTreeSet::new())?;
    let texts = Texts::open(io, &Path::new(FOLDER).join(text_name(into.segment)))?;
    let (rows, words) = rig.opened(&Path::new(FOLDER).join(lex_name(into.segment)).to_string_lossy())?;
    let counts = (thin(expected.keyed.len()), thin(expected.contents.len()));
    assert_eq!((done.segment.rows, done.contents), counts, "seed {seed}");
    assert_eq!((rows.count(), texts.hashes().count()), counts, "seed {seed}");
    let told = |keyed: &[Keyed]| keyed.iter().map(|one| (one.span, one.key, one.marked)).collect::<Vec<_>>();
    assert_eq!(told(&rows.keyed(io, 0..rows.count())?), told(&expected.keyed), "seed {seed}");
    for keyed in &expected.keyed {
        let found = rows.keys().find(io, &keyed.key)?.ok_or("a key")?;
        assert_eq!(expected.keyed.get(usize::try_from(found)?).map(|one| one.key), Some(keyed.key), "seed {seed}");
    }
    for (number, content) in (0..).zip(&expected.contents) {
        assert_eq!(&kept(io, &texts, number)?, content, "seed {seed}");
        assert_eq!(texts.hashes().find(io, content.hash.bytes())?, Some(number), "seed {seed}");
    }
    for (word, held) in VOCABULARY.iter().zip(&expected.postings) {
        assert_eq!(&postings(io, &words, word)?, held, "seed {seed}, word {word}");
    }
    Ok(())
}

#[test]
fn what_outlives_a_merge_answers_as_before_at_its_new_number_whatever_died_before_it() -> Tested {
    let (mut without_a_row, mut dead_before_live) = (0, 0);
    for seed in 0..SEEDS {
        let mut seeded = Seeded::new(seed);
        let all: Vec<Written> = (0..SEGMENTS * TEXTS).map(|number| written(&mut seeded, number)).collect();
        let rig = Rig::new();
        let snapshot = published(&rig, &all)?;
        let live: Vec<ContentHash> =
            all.iter().filter(|one| one.held).map(|one| ContentHash::of(one.text.as_bytes())).collect();
        let parts = snapshot.parts().iter().map(|part| buried(rig.io(), part, &live)).collect::<Result<Vec<_>, _>>()?;
        let expected = outliving(rig.io(), &parts, &live)?;
        assert_merged(&rig, &parts, &expected, seed)?;
        without_a_row += all.iter().filter(|one| !one.held && one.text.trim().is_empty()).count();
        dead_before_live += expected.dead_before_live;
    }
    assert!(without_a_row > 5 && dead_before_live > 20, "{without_a_row}, {dead_before_live}");
    Ok(())
}

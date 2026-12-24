use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::num::at;
use sift_core::rows::RowSet;
use sift_index::collection::Collection;
use sift_index::lex::RULES;
use sift_index::merge::{Merged, Target, join, merged};
use sift_index::snapshot::{Opened, Part};
use sift_index::texts::Texts;
use sift_index::vectors::{Extent, Vectors};
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, Conversion, Manifest, Segment, lex_name, text_name, vector_name};
use sift_testkit::imprints::imprint;
use sift_testkit::kit::{Kit, filled};

use crate::rig::{FOLDER, LEX_TAGS, Rig, Tested, segment};
use crate::vectors::vectored;

const WIDTH: u32 = 8;

pub(crate) fn two_syncs() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = filled()?;
    kit.sync()?;
    kit.tree.put("notes/extra.md", "# Extra\n\nfresh words about harbor tides\n");
    kit.sync()?;
    Ok(kit)
}

pub(crate) fn attached(kit: &Kit) -> Result<Vec<Part>, Box<dyn std::error::Error>> {
    let before = kit.collection.snapshot();
    let mut manifest = before.manifest().clone();
    for segment in &mut manifest.segments {
        let half = segment.rows / 2;
        for (first, rows) in [(half, segment.rows.saturating_sub(half)), (0, half)] {
            let id = kit.collection.fresh();
            let held = vec![vec![1.0_f32; 8]; usize::try_from(rows)?];
            let name = vector_name(segment.id, id);
            let imprint = kit.collection.files().place(&name, &vectored(first, WIDTH, &held))?;
            segment.parts.push(Attached { id, first, rows, imprint });
        }
    }
    Ok(kit.collection.turn().publish(manifest)?.parts().to_vec())
}

pub(crate) fn live(parts: &[&Part]) -> u32 {
    parts.iter().map(|part| part.opened.rows.count().saturating_sub(part.dead.count())).sum()
}

pub(crate) fn target(kit: &Kit) -> Target {
    Target { segment: kit.collection.fresh(), vectors: kit.collection.fresh() }
}

#[test]
fn merged_segments_hold_the_rows_and_contents_of_their_parts() -> Tested {
    let kit = two_syncs()?;
    let snapshot = kit.collection.snapshot();
    let parts: Vec<&Part> = snapshot.parts().iter().collect();
    let into = target(&kit);
    let done = merged(&kit.collection, &parts, into, &BTreeSet::new())?;
    assert_eq!(done.segment.rows, live(&parts));
    let contents: u32 = parts.iter().map(|part| part.opened.texts.hashes().count()).sum();
    assert_eq!((done.contents, done.segment.parts.len(), done.kept.len()), (contents, 0, parts.len()));
    let rig = Rig::over(Arc::clone(&kit.files));
    let folder = Path::new(FOLDER);
    let texts = Texts::open(rig.io(), &folder.join(text_name(into.segment)))?;
    assert_eq!(texts.hashes().count(), contents);
    let text = imprint(rig.io(), &folder.join(text_name(into.segment)))?;
    let lex = imprint(rig.io(), &folder.join(lex_name(into.segment)))?;
    assert_eq!(
        done.segment,
        Segment { id: into.segment, rows: live(&parts), text, lex, rules: RULES, ..Segment::default() }
    );
    let (rows, words) = rig.opened(&folder.join(lex_name(into.segment)).to_string_lossy())?;
    assert_eq!(rows.count(), done.segment.rows);
    let mut harbor = 0_u32;
    for part in &parts {
        harbor = harbor.saturating_add(part.opened.words.held(rig.io(), "harbor")?);
    }
    assert_eq!(words.held(rig.io(), "harbor")?, harbor);
    let before = live(parts.get(..1).unwrap_or_default());
    let second = done.kept.get(1).ok_or("kept")?;
    assert_eq!((second.row(0), second.row(1)), (Some(before), Some(before.saturating_add(1))));
    Ok(())
}

#[test]
fn dead_rows_and_contents_left_without_live_rows_are_dropped_from_a_merge() -> Tested {
    let kit = two_syncs()?;
    let snapshot = kit.collection.snapshot();
    let first = snapshot.parts().first().ok_or("part")?;
    let mut dead = RowSet::empty(first.opened.rows.count());
    for row in 0..first.opened.rows.count() {
        dead.insert(row);
    }
    let thinned = Part { dead: Arc::new(dead), ..first.clone() };
    let rest: Vec<&Part> = snapshot.parts().iter().skip(1).collect();
    let done = merged(&kit.collection, &[&[&thinned], rest.as_slice()].concat(), target(&kit), &BTreeSet::new())?;
    assert_eq!(done.segment.rows, live(&rest));
    let contents: u32 = rest.iter().map(|part| part.opened.texts.hashes().count()).sum();
    assert_eq!(done.contents, contents);
    assert_eq!(done.kept.first().and_then(|part| part.row(0)), None);
    Ok(())
}

#[test]
fn vectors_are_carried_into_the_merge_when_every_part_is_covered() -> Tested {
    let kit = two_syncs()?;
    let parts = attached(&kit)?;
    let borrowed: Vec<&Part> = parts.iter().collect();
    let into = target(&kit);
    let done = merged(&kit.collection, &borrowed, into, &BTreeSet::new())?;
    let rig = Rig::over(Arc::clone(&kit.files));
    let path = Path::new(FOLDER).join(vector_name(into.segment, into.vectors));
    let carried = Attached { id: into.vectors, first: 0, rows: done.segment.rows, imprint: imprint(rig.io(), &path)? };
    assert_eq!(done.segment.parts, [carried]);
    let vectors = Vectors::open(rig.io(), &path, 1)?;
    assert_eq!((vectors.first(), vectors.rows(), vectors.width()), (0, done.segment.rows, WIDTH));
    Ok(())
}

#[test]
fn a_part_whose_vectors_do_not_cover_it_is_merged_without_vectors_and_never_joined() -> Tested {
    let kit = two_syncs()?;
    let parts = attached(&kit)?;
    let first = parts.first().ok_or("part")?;
    let bare = first.holding(Vec::new());
    let rest: Vec<&Part> = parts.iter().skip(1).collect();
    let done = merged(&kit.collection, &[&[&bare], rest.as_slice()].concat(), target(&kit), &BTreeSet::new())?;
    assert_eq!(done.segment.parts.len(), 0);
    let rows = first.opened.rows.count();
    let name = vector_name(first.opened.id, kit.collection.fresh());
    let refused = join(&kit.collection, first, &name, Extent { first: 0, rows: rows.saturating_add(1), width: WIDTH });
    assert_eq!(
        refused,
        Err(Failure::Refused {
            path: kit.collection.folder().join(&name),
            reason: "the vectors of the segments to merge do not cover their rows".to_owned(),
        })
    );
    let joined = vector_name(first.opened.id, kit.collection.fresh());
    let named = join(&kit.collection, first, &joined, Extent { first: 0, rows, width: WIDTH })?;
    let rig = Rig::over(Arc::clone(&kit.files));
    let opened = Vectors::open(rig.io(), &Path::new(FOLDER).join(&joined), 1)?;
    assert_eq!(opened.rows(), rows);
    assert_eq!(named, imprint(rig.io(), &Path::new(FOLDER).join(&joined))?);
    Ok(())
}

#[test]
fn a_merge_keeps_the_rules_and_the_conversions_its_parts_were_made_with() -> Tested {
    let kit = two_syncs()?;
    let snapshot = kit.collection.snapshot();
    let made_with = vec![Conversion { name: "reader".to_owned(), version: 3 }];
    let rules = RULES.saturating_add(7);
    let parts: Vec<Part> =
        snapshot.parts().iter().map(|part| Part { rules, converts: made_with.clone(), ..part.clone() }).collect();
    let borrowed: Vec<&Part> = parts.iter().collect();
    let done = merged(&kit.collection, &borrowed, target(&kit), &BTreeSet::new())?;
    assert_eq!((done.segment.rules, done.segment.converts), (rules, made_with));
    Ok(())
}

struct Pair {
    rig: Rig,
    collection: Collection,
    parts: Vec<Part>,
}

fn pair() -> Result<Pair, Box<dyn std::error::Error>> {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let segments =
        vec![segment(&collection, &["alpha", "beta", "gamma", "delta"])?, segment(&collection, &["alpha", "zeta"])?];
    let parts = collection.turn().publish(Manifest { segments, ..Manifest::default() })?.parts().to_vec();
    assert_eq!(parts.iter().map(|part| part.opened.rows.count()).collect::<Vec<_>>(), [4, 2]);
    Ok(Pair { rig, collection, parts })
}

impl Pair {
    fn run(&self, part: &Part, first: u32, rows: &[Vec<f32>]) -> Result<Arc<Vectors>, Box<dyn std::error::Error>> {
        let width = u32::try_from(rows.first().map_or(0, Vec::len))?;
        let name = vector_name(part.opened.id, self.collection.fresh());
        self.collection.files().place(&name, &vectored(first, width, rows))?;
        Ok(Arc::new(Vectors::open(self.rig.io(), &self.path(&name), self.collection.fresh())?))
    }

    fn path(&self, name: &str) -> PathBuf {
        self.collection.folder().join(name)
    }

    fn merged(&self, parts: &[&Part]) -> Result<Merged, Failure> {
        let into = Target { segment: self.collection.fresh(), vectors: self.collection.fresh() };
        merged(&self.collection, parts, into, &BTreeSet::new())
    }
}

fn distinct(first: u32, rows: u32, width: usize) -> Vec<Vec<f32>> {
    let row = |shift: usize| {
        let mut row = vec![0.0; width];
        row.first_mut().into_iter().for_each(|value| *value = 1.0);
        row.rotate_right(shift);
        row
    };
    (0..width).cycle().skip(at(first)).take(at(rows)).map(row).collect()
}

#[test]
fn the_vector_files_of_a_part_are_carried_in_the_order_of_their_rows_however_they_are_listed() -> Tested {
    let pair = pair()?;
    let part = pair.parts.first().ok_or("a part")?;
    let runs = [pair.run(part, 0, &distinct(0, 1, 8))?, pair.run(part, 1, &distinct(1, 3, 8))?];
    let span = Extent { first: 0, rows: 4, width: WIDTH };
    let named = |held: Vec<Arc<Vectors>>| {
        join(&pair.collection, &part.holding(held), &vector_name(part.opened.id, pair.collection.fresh()), span)
    };
    let whole = pair.collection.files().place("seg/0.vec-900", &vectored(0, WIDTH, &distinct(0, 4, 8)))?;
    assert_eq!(named(runs.to_vec())?, whole);
    assert_eq!(named(runs.iter().rev().map(Arc::clone).collect())?, whole);
    Ok(())
}

#[test]
fn parts_whose_vectors_have_other_widths_are_merged_without_vectors() -> Tested {
    let pair = pair()?;
    let [older, newer] = pair.parts.as_slice() else { return Err("two parts".into()) };
    for (width, files) in [(8, 1), (16, 0)] {
        let one = older.holding(vec![pair.run(older, 0, &distinct(0, 4, 8))?]);
        let other = newer.holding(vec![pair.run(newer, 0, &distinct(0, 2, width))?]);
        let done = pair.merged(&[&one, &other])?;
        assert_eq!((done.segment.rows, done.segment.parts.len()), (6, files), "width {width}");
    }
    Ok(())
}

#[test]
fn a_hit_past_the_rows_of_a_segment_is_passed_over_when_it_is_merged() -> Tested {
    let pair = pair()?;
    let [older, newer] = pair.parts.as_slice() else { return Err("two parts".into()) };
    let (rig, id) = (&pair.rig, older.opened.id);
    for (stray, rows_of_alpha) in [(0, vec![0, 4]), (4, vec![4]), (5, vec![4]), (127, vec![4])] {
        let mut sections = rig.sections(&pair.path(&lex_name(id)).to_string_lossy(), &LEX_TAGS)?;
        let hits = sections.iter_mut().find(|(tag, _)| tag == "hits").ok_or("the hits")?;
        *hits.1.first_mut().ok_or("a hit")? = stray;
        let path = format!("strayed-{stray}.lex");
        rig.written(&path, &sections)?;
        let (rows, words) = rig.opened(&path)?;
        let strayed = Part { opened: Arc::new(Opened { id, texts: rig.texts(id)?, rows, words }), ..older.clone() };
        let done = pair.merged(&[&strayed, newer])?;
        let (_, merged_words) = rig.opened(&pair.path(&lex_name(done.segment.id)).to_string_lossy())?;
        let alpha = merged_words.list(rig.io(), "alpha")?.ok_or("the list of alpha")?;
        assert_eq!(alpha.postings().map(|posting| posting.row).collect::<Vec<_>>(), rows_of_alpha, "stray {stray}");
    }
    Ok(())
}

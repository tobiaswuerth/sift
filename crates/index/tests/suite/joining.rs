use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use sift_core::rows::RowSet;
use sift_index::merge::{Merged, merged};
use sift_index::rows::{Rows, Span};
use sift_index::snapshot::Part;
use sift_index::texts::Texts;
use sift_store::manifest::{lex_name, text_name};
use sift_testkit::kit::Kit;

use crate::merging::{attached, target, two_syncs};
use crate::rig::{FOLDER, Rig, Tested};

struct Joined {
    rig: Rig,
    done: Merged,
    texts: Texts,
    rows: Rows,
}

fn joined(kit: &Kit, parts: &[&Part]) -> Result<Joined, Box<dyn std::error::Error>> {
    let into = target(kit);
    let done = merged(&kit.collection, parts, into, &BTreeSet::new())?;
    let rig = Rig::over(Arc::clone(&kit.files));
    let texts = Texts::open(rig.io(), &Path::new(FOLDER).join(text_name(into.segment)))?;
    let (rows, _) = rig.opened(&Path::new(FOLDER).join(lex_name(into.segment)).to_string_lossy())?;
    Ok(Joined { rig, done, texts, rows })
}

fn offsets(parts: &[&Part]) -> Vec<u32> {
    let mut before = 0_u32;
    parts
        .iter()
        .map(|part| {
            let offset = before;
            before = before.saturating_add(part.opened.texts.hashes().count());
            offset
        })
        .collect()
}

#[test]
fn every_row_text_and_key_of_a_part_is_found_again_in_the_merge_where_it_was_moved_to() -> Tested {
    let kit = two_syncs()?;
    let snapshot = kit.collection.snapshot();
    let parts: Vec<&Part> = snapshot.parts().iter().collect();
    let held = joined(&kit, &parts)?;
    let io = held.rig.io();
    let mut moved = 0_u32;
    for ((part, offset), kept) in parts.iter().zip(offsets(&parts)).zip(&held.done.kept) {
        for (row, keyed) in (0..).zip(part.opened.rows.keyed(io, 0..part.opened.rows.count())?) {
            let row_now = kept.row(row).ok_or("row")?;
            let span = Span { content: keyed.span.content.saturating_add(offset), ..keyed.span };
            assert_eq!(held.rows.span(io, row_now)?, Some(span), "row {row}");
            assert_eq!(held.rows.keys().find(io, &keyed.key)?, Some(row_now), "key of row {row}");
            moved = moved.saturating_add(1);
        }
        for content in 0..part.opened.texts.hashes().count() {
            let old = part.opened.texts.content(io, content)?.ok_or("content")?;
            let content_now = content.saturating_add(offset);
            assert_eq!(held.texts.hashes().find(io, old.hash.bytes())?, Some(content_now));
            let last = old.lines;
            assert_eq!(held.texts.lines(io, content_now, 1, last)?, part.opened.texts.lines(io, content, 1, last)?);
        }
    }
    assert_eq!(moved, held.done.segment.rows);
    Ok(())
}

#[test]
fn keys_that_two_parts_share_are_found_in_the_part_that_comes_first() -> Tested {
    let kit = two_syncs()?;
    let snapshot = kit.collection.snapshot();
    let first = snapshot.parts().first().ok_or("part")?;
    let held = joined(&kit, &[first, first])?;
    let io = held.rig.io();
    let kept = held.done.kept.first().ok_or("kept")?;
    for (row, keyed) in (0..).zip(first.opened.rows.keyed(io, 0..first.opened.rows.count())?) {
        assert_eq!(held.rows.keys().find(io, &keyed.key)?, kept.row(row), "row {row}");
    }
    for content in 0..first.opened.texts.hashes().count() {
        let old = first.opened.texts.content(io, content)?.ok_or("content")?;
        assert_eq!(held.texts.hashes().find(io, old.hash.bytes())?, Some(content));
    }
    Ok(())
}

#[test]
fn parts_without_a_live_row_are_merged_without_vectors() -> Tested {
    let kit = two_syncs()?;
    let parts = attached(&kit)?;
    let dead: Vec<Part> = parts
        .iter()
        .map(|part| {
            let mut gone = RowSet::empty(part.opened.rows.count());
            (0..part.opened.rows.count()).for_each(|row| gone.insert(row));
            Part { dead: Arc::new(gone), ..part.clone() }
        })
        .collect();
    let borrowed: Vec<&Part> = dead.iter().collect();
    let done = merged(&kit.collection, &borrowed, target(&kit), &BTreeSet::new())?;
    assert_eq!((done.segment.rows, done.segment.parts.len()), (0, 0));
    Ok(())
}

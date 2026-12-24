use std::collections::BTreeSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_core::rows::RowSet;
use sift_index::lex::Row;
use sift_index::merge::{Target, merged};
use sift_index::segment::built;
use sift_index::snapshot::Part;
use sift_index::texts::Texts;
use sift_store::manifest::Manifest;
use sift_testkit::kit::drafted;

use crate::lexicon::row;
use crate::rig::{LEX_TAGS, Rig, TEXT_TAGS, Tested, segment, text_path};

const WORD: u32 = 1 << 16;

fn target(rig: &Rig) -> Result<Target, sift_store::failure::Failure> {
    let collection = rig.collection()?;
    Ok(Target { segment: collection.fresh(), vectors: collection.fresh() })
}

#[test]
fn zero_row_segments_open_and_merge() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let empty = built(&collection, collection.fresh(), Vec::new())?;
    let blank = drafted(ContentHash::of(b""), plain(""), &[], Policy::STANDARD);
    let content = built(&collection, collection.fresh(), vec![blank])?;
    assert_eq!((empty.rows, content.rows), (0, 0));
    let published = collection.turn().publish(Manifest { segments: vec![empty, content], ..Manifest::default() })?;
    assert_eq!(published.parts().len(), 2);
    let parts: Vec<&Part> = published.parts().iter().collect();
    let rested = BTreeSet::from([ContentHash::of(b"")]);
    let done = merged(&collection, &parts, target(&rig)?, &rested)?;
    assert_eq!((done.segment.rows, done.contents, done.kept.len()), (0, 1, 2));
    assert!(done.kept.iter().all(|kept| kept.bare().is_empty()));
    let unheld = merged(&collection, &parts, target(&rig)?, &BTreeSet::new())?;
    assert_eq!((unheld.segment.rows, unheld.contents, unheld.kept.len()), (0, 0, 2));
    let bare: Vec<ContentHash> = unheld.kept.iter().flat_map(|kept| kept.bare().to_vec()).collect();
    assert_eq!(bare, [ContentHash::of(b"")]);
    Ok(())
}

#[test]
fn a_segment_whose_row_count_differs_from_its_word_index_is_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["alpha"])?;
    let published = collection.turn().publish(Manifest { segments: vec![made], ..Manifest::default() })?;
    let mut larger = published.manifest().segments.first().ok_or("segment")?.clone();
    larger.rows = larger.rows.saturating_add(1);
    let refused = collection.turn().publish(Manifest { segments: vec![larger], ..published.manifest().clone() });
    assert_eq!(
        refused.err(),
        Some(sift_store::failure::Failure::Damaged(crate::rig::lex_path(
            published.manifest().segments.first().ok_or("segment")?.id
        )))
    );
    assert_eq!(collection.snapshot().manifest().number, published.manifest().number);
    Ok(())
}

#[test]
fn a_loss_that_no_segment_owns_strips_nothing() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["alpha"])?;
    let published = collection.turn().publish(Manifest { segments: vec![made], ..Manifest::default() })?;
    let folder = Path::new("store");
    let stray = folder.join("seg/999.vec-1");
    let kept = published.without(folder, &sift_store::failure::Failure::Damaged(stray));
    assert_eq!(kept.map(|snapshot| snapshot.manifest().segments.len()), None);
    Ok(())
}

#[test]
fn a_segment_whose_rows_are_all_dead_midway_merges_to_nothing() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["# One\nalpha\n", "beta"])?;
    let published = collection.turn().publish(Manifest { segments: vec![made], ..Manifest::default() })?;
    let part = published.parts().first().ok_or("part")?;
    let dead = {
        let mut dead = RowSet::empty(part.opened.rows.count());
        (0..part.opened.rows.count()).for_each(|row| dead.insert(row));
        Arc::new(dead)
    };
    let gone = Part { dead, ..part.clone() };
    let done = merged(&collection, &[&gone], target(&rig)?, &BTreeSet::new())?;
    assert_eq!((done.segment.rows, done.contents), (0, 0));
    Ok(())
}

#[test]
fn a_segment_of_one_word_in_sixty_five_thousand_passages_is_built_and_read() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let text = "word ".repeat(usize::try_from(WORD)?);
    let policy = Policy::new(1, 1).ok_or("policy")?;
    let draft = drafted(ContentHash::of(text.as_bytes()), plain(&text), &[], policy);
    let made = built(&collection, collection.fresh(), vec![draft])?;
    assert_eq!(made.rows, WORD);
    let published = collection.turn().publish(Manifest { segments: vec![made], ..Manifest::default() })?;
    let io = rig.io();
    let part = published.parts().first().ok_or("part")?;
    let words = &part.opened.words;
    assert_eq!(words.held(io, "word")?, WORD);
    let list = words.list(io, "word")?.ok_or("list")?;
    assert_eq!(list.rows().count(), usize::try_from(WORD)?);
    let spans = part.opened.rows.spans(io, 0..part.opened.rows.count())?;
    assert_eq!(spans.len(), usize::try_from(WORD)?);
    let first = part.opened.passages(io, spans.get(..1).ok_or("one place")?)?;
    assert_eq!(first, ["word "]);
    let wanted = sift_index::best::Wanted { list, rarity: sift_core::score::rarity(u64::from(WORD), u64::from(WORD)) };
    let best = crate::searching::best(io, &[wanted], &RowSet::empty(WORD), 5, &mut || false)?;
    assert_eq!((best.found.iter().map(|found| found.row).collect::<Vec<_>>(), best.whole), (vec![0, 1, 2, 3, 4], true));
    Ok(())
}

fn with_sections(
    rig: &Rig,
    name: &str,
    from: &str,
    tags: &[&str],
    edit: impl Fn(&str, &mut Vec<u8>),
) -> Result<(), sift_store::failure::Failure> {
    let mut sections = rig.sections(from, tags)?;
    for (tag, bytes) in &mut sections {
        edit(tag, bytes);
    }
    rig.written(name, &sections)
}

#[test]
fn row_heads_that_do_not_ascend_are_damaged() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..300_u32).map(|number| row(number / 128, 1, number, &[("a", 1)])).collect();
    rig.lexed("sound.lex", rows)?;
    let broken: Vec<u8> = [2_u32, 1, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    with_sections(&rig, "bad.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "row-heads" {
            *bytes = broken.clone();
        }
    })?;
    assert_eq!(rig.opened("bad.lex").err(), Some(sift_store::failure::Failure::Damaged("bad.lex".into())));
    Ok(())
}

#[test]
fn row_heads_that_do_not_name_the_first_row_of_a_block_are_damaged() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..300_u32).map(|number| row(number / 128, 1, number, &[("a", 1)])).collect();
    rig.lexed("sound.lex", rows)?;
    let broken: Vec<u8> = [0_u32, 0, 0].into_iter().flat_map(u32::to_le_bytes).collect();
    with_sections(&rig, "bad.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "row-heads" {
            *bytes = broken.clone();
        }
    })?;
    let (table, _) = rig.opened("bad.lex")?;
    assert_eq!(table.rows_of(rig.io(), 1), Err(sift_store::failure::Failure::Damaged("bad.lex".into())));
    Ok(())
}

#[test]
fn term_blocks_that_do_not_start_at_zero_or_hide_terms_are_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", vec![row(0, 1, 0, &[("alpha", 1)])])?;
    let mut head = sift_core::wire::Writer::default();
    head.text("alpha");
    for number in [1_u64, 0, 0] {
        head.number(number);
    }
    let far = head.finish();
    with_sections(&rig, "far.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "term-heads" {
            *bytes = far.clone();
        }
    })?;
    assert_eq!(rig.opened("far.lex").err(), Some(sift_store::failure::Failure::Damaged("far.lex".into())));
    with_sections(&rig, "bare.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "term-heads" {
            bytes.clear();
        }
    })?;
    assert_eq!(rig.opened("bare.lex").err(), Some(sift_store::failure::Failure::Damaged("bare.lex".into())));
    Ok(())
}

#[test]
fn a_list_whose_most_impact_is_understated_is_damaged() -> Tested {
    let rig = Rig::new();
    rig.lexed("sound.lex", vec![row(0, 1, 0, &[("alpha", 9)])])?;
    with_sections(&rig, "low.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "heads"
            && let Some(last) = bytes.last_mut()
        {
            *last = 1;
        }
    })?;
    let (_, words) = rig.opened("low.lex")?;
    assert_eq!(
        words.list(rig.io(), "alpha").map(|list| list.map(|list| list.held)),
        Err(sift_store::failure::Failure::Damaged("low.lex".into()))
    );
    Ok(())
}

#[test]
fn a_list_whose_heads_repeat_a_range_is_damaged() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..300_u32).map(|number| row(0, 1, number, &[("alpha", 1)])).collect();
    rig.lexed("sound.lex", rows)?;
    with_sections(&rig, "repeat.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "heads"
            && let Some(step) = bytes.get_mut(3)
        {
            *step = 0;
        }
    })?;
    let (_, words) = rig.opened("repeat.lex")?;
    assert_eq!(
        words.list(rig.io(), "alpha").map(|list| list.map(|list| list.held)),
        Err(sift_store::failure::Failure::Damaged("repeat.lex".into()))
    );
    Ok(())
}

#[test]
fn a_list_whose_range_would_run_past_the_last_row_is_damaged() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..129_u32).map(|number| row(0, number, number, &[("alpha", 9)])).collect();
    rig.lexed("sound.lex", rows)?;
    let mut head = sift_core::wire::Writer::default();
    head.number(u64::from(33_554_432_u32));
    head.byte(0);
    head.byte(9);
    let forged = head.finish();
    with_sections(&rig, "over.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "heads" {
            *bytes = forged.clone();
        }
    })?;
    let (_, words) = rig.opened("over.lex")?;
    assert_eq!(
        words.list(rig.io(), "alpha").map(|list| list.map(|list| list.held)),
        Err(sift_store::failure::Failure::Damaged("over.lex".into()))
    );
    Ok(())
}

#[test]
fn sorted_heads_that_do_not_ascend_are_damaged() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..1025_u32).map(|number| row(0, 1, number, &[])).collect();
    rig.lexed("sound.lex", rows)?;
    with_sections(&rig, "bad.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "key-heads" {
            let (first, rest) = bytes.split_at_mut(16);
            if let Some(second) = rest.get_mut(..16) {
                first.swap_with_slice(second);
            }
        }
    })?;
    assert_eq!(rig.opened("bad.lex").err(), Some(sift_store::failure::Failure::Damaged("bad.lex".into())));
    Ok(())
}

#[test]
fn sorted_entries_that_do_not_ascend_are_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["# One\nalpha\n", "beta"])?;
    let path = text_path(made.id).to_string_lossy().into_owned();
    with_sections(&rig, "bad.text", &path, &TEXT_TAGS, |tag, bytes| {
        if tag == "by-hash" {
            let (first, rest) = bytes.split_at_mut(36);
            if let Some(second) = rest.get_mut(..36) {
                first.swap_with_slice(second);
            }
        }
    })?;
    let texts = Texts::open(rig.io(), Path::new("bad.text"))?;
    let hash = ContentHash::of(b"# One\nalpha\n");
    assert_eq!(
        texts.hashes().find(rig.io(), hash.bytes()),
        Err(sift_store::failure::Failure::Damaged(PathBuf::from("bad.text")))
    );
    Ok(())
}

#[test]
fn sorted_heads_for_many_contents_are_searched() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let texts: Vec<String> = (0..1025).map(|number| format!("note {number}")).collect();
    let borrowed: Vec<&str> = texts.iter().map(String::as_str).collect();
    let made = segment(&collection, &borrowed)?;
    let opened = rig.texts(made.id)?;
    assert_eq!(opened.hashes().find(rig.io(), ContentHash::of(b"note 1024").bytes())?, Some(1024));
    Ok(())
}

#[test]
fn a_sorted_entry_that_names_a_place_past_the_end_is_damaged() -> Tested {
    let rig = Rig::new();
    let rows: Vec<Row> = (0..3_u32).map(|number| row(0, 1, number, &[])).collect();
    rig.lexed("sound.lex", rows)?;
    with_sections(&rig, "past.lex", "sound.lex", &LEX_TAGS, |tag, bytes| {
        if tag == "by-key"
            && let Some(number) = bytes.get_mut(16..20)
        {
            number.copy_from_slice(&99_u32.to_le_bytes());
        }
    })?;
    let (table, _) = rig.opened("past.lex")?;
    assert_eq!(
        table.keys().find(rig.io(), &crate::lexicon::key(0)),
        Err(sift_store::failure::Failure::Damaged("past.lex".into()))
    );
    Ok(())
}

fn long() -> String {
    let mut long = String::new();
    for line in 1..=4000 {
        writeln!(long, "line {line} of the long text").ok();
    }
    long
}

#[test]
fn contents_whose_offset_is_not_a_line_start_are_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let text = long();
    built(&collection, id, vec![drafted(ContentHash::of(text.as_bytes()), plain(&text), &[], Policy::STANDARD)])?;
    let path = text_path(id).to_string_lossy().into_owned();
    with_sections(&rig, "gap.text", &path, &TEXT_TAGS, |tag, bytes| {
        if tag == "contents"
            && let Some(place) = bytes.get_mut(40..44)
        {
            place.copy_from_slice(&1_u32.to_le_bytes());
        }
    })?;
    let texts = Texts::open(rig.io(), Path::new("gap.text"))?;
    assert_eq!(texts.lines(rig.io(), 0, 1, 1), Err(sift_store::failure::Failure::Damaged(PathBuf::from("gap.text"))));
    Ok(())
}

#[test]
fn frames_whose_raw_size_passes_their_bound_are_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let text = long();
    built(&collection, id, vec![drafted(ContentHash::of(text.as_bytes()), plain(&text), &[], Policy::STANDARD)])?;
    let path = text_path(id).to_string_lossy().into_owned();
    with_sections(&rig, "wide.text", &path, &TEXT_TAGS, |tag, bytes| {
        if tag == "frame-index"
            && let Some(raw) = bytes.get_mut(12..16)
        {
            raw.copy_from_slice(&u32::MAX.to_le_bytes());
        }
    })?;
    let texts = Texts::open(rig.io(), Path::new("wide.text"))?;
    assert_eq!(texts.lines(rig.io(), 0, 1, 1), Err(sift_store::failure::Failure::Damaged(PathBuf::from("wide.text"))));
    Ok(())
}

#[test]
fn marks_outside_the_lines_or_out_of_order_are_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["# Top\nalpha\n"])?;
    let path = text_path(made.id).to_string_lossy().into_owned();
    with_sections(&rig, "outside.text", &path, &TEXT_TAGS, |tag, bytes| {
        if tag == "marks"
            && let Some(last) = bytes.get_mut(2)
        {
            *last = 9;
        }
    })?;
    let texts = Texts::open(rig.io(), Path::new("outside.text"))?;
    let content = texts.content(rig.io(), 0)?.ok_or("content")?;
    assert_eq!(
        texts.marks(rig.io(), &content).map(|marks| marks.len()),
        Err(sift_store::failure::Failure::Damaged(PathBuf::from("outside.text")))
    );
    Ok(())
}

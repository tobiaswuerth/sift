use std::collections::BTreeSet;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_index::collection::Collection;
use sift_index::frames::FRAME_TARGET;
use sift_index::merge::{Target, merged};
use sift_index::segment::{Derived, built};
use sift_index::snapshot::Part;
use sift_index::texts::Texts;
use sift_store::failure::Failure;
use sift_store::manifest::{Manifest, Segment};
use sift_testkit::seeded::Seeded;

use crate::rig::{Rig, TEXT_TAGS, Tested, text_path};

const SEEDS: u64 = 12;
const MOST_LINES: u64 = 4;

fn draft(number: usize, text: &str) -> Derived {
    let hash = ContentHash::of(format!("{number}:{text}").as_bytes());
    Derived { hash, converted: plain(text), fields: Vec::new(), cuts: Vec::new(), convert: None }
}

pub(crate) fn stored(collection: &Collection, first: usize, sources: &[String]) -> Result<Segment, Failure> {
    let drafts = (first..).zip(sources).map(|(number, text)| draft(number, text));
    built(collection, collection.fresh(), drafts.collect())
}

fn told(rig: &Rig, id: u64) -> Result<Vec<String>, Failure> {
    let sections = rig.sections(&text_path(id).to_string_lossy(), &TEXT_TAGS)?;
    Ok(sections.iter().map(|(tag, bytes)| format!("{tag}: {}, {:?}", bytes.len(), ContentHash::of(bytes))).collect())
}

fn assert_every_line_is_read(rig: &Rig, texts: &Texts, sources: &[String], drawn: &str) -> Tested {
    for (number, source) in (0..).zip(sources) {
        let laid = plain(source);
        let count = texts.content(rig.io(), number)?.ok_or("a content")?.lines;
        assert_eq!(count, laid.lines(), "{drawn}, text {number}");
        for line in 1..=count {
            let read = texts.lines(rig.io(), number, line, line)?;
            assert_eq!(read, [laid.span(line, line)], "{drawn}, text {number}, line {line}");
        }
    }
    Ok(())
}

#[test]
fn a_blank_last_line_in_a_frame_of_its_own_is_read_though_a_text_without_a_line_follows() -> Tested {
    let rig = Rig::new();
    let sources = [format!("{}\n\n", "x".repeat(70_000)), String::new(), "after".to_owned()];
    let texts = rig.texts(stored(&rig.collection()?, 0, &sources)?.id)?;
    assert_eq!(texts.lines(rig.io(), 0, 2, 2)?, [""]);
    assert_every_line_is_read(&rig, &texts, &sources, "by hand")
}

fn line(seeded: &mut Seeded) -> String {
    let length = match seeded.below(6) {
        0 | 1 => 0,
        2 => FRAME_TARGET / 2,
        3 => FRAME_TARGET.saturating_sub(1),
        4 => FRAME_TARGET,
        _ => usize::try_from(seeded.below(40)).unwrap_or(0),
    };
    "granite basalt ".chars().cycle().take(length).collect::<String>().replace(' ', "-")
}

fn source(seeded: &mut Seeded) -> String {
    let lines: Vec<String> = (0..seeded.below(MOST_LINES)).map(|_| line(seeded)).collect();
    let end = if seeded.below(2) == 0 { "\n" } else { "" };
    format!("{}{end}", lines.join("\n"))
}

#[test]
fn every_line_of_any_texts_is_read_alone_and_a_merge_writes_them_byte_for_byte_as_a_build_does() -> Tested {
    for seed in 0..SEEDS {
        let mut seeded = Seeded::new(seed);
        let sources: Vec<String> = (0..8).map(|_| source(&mut seeded)).collect();
        let rig = Rig::new();
        let collection = rig.collection()?;
        let whole = stored(&collection, 0, &sources)?;
        let drawn = format!("seed {seed}");
        assert_every_line_is_read(&rig, &rig.texts(whole.id)?, &sources, &drawn)?;
        let cut = usize::try_from(seeded.below(9))?;
        let (head, tail) = sources.split_at(cut);
        let segments = vec![stored(&collection, 0, head)?, stored(&collection, cut, tail)?];
        let snapshot = collection.turn().publish(Manifest { segments, lacking: true, ..Manifest::default() })?;
        let into = Target { segment: collection.fresh(), vectors: collection.fresh() };
        merged(&collection, &snapshot.parts().iter().collect::<Vec<&Part>>(), into, &BTreeSet::new())?;
        assert_eq!(told(&rig, into.segment)?, told(&rig, whole.id)?, "{drawn}, cut at {cut}");
    }
    Ok(())
}

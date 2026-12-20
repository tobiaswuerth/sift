use std::fmt::Write;
use std::path::Path;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_core::wire::Writer;
use sift_index::merge::{Target, merged};
use sift_index::segment::built;
use sift_index::texts::{Content, Texts};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::manifest::{FORMAT, Manifest, PRIOR, Segment, text_name};
use sift_store::publish::publish;
use sift_testkit::imprints::imprint;
use sift_testkit::kit::drafted;

use crate::frames::legacy_squeezed;
use crate::rig::{FOLDER, Rig, SectionList, TEXT_TAGS, Tested, segment, text_path};

const LEGACY_FRAME: usize = 32 << 10;

fn section(sections: &[(String, Vec<u8>)], tag: &str) -> Vec<u8> {
    sections.iter().find(|(name, _)| name == tag).map_or_else(Vec::new, |(_, bytes)| bytes.clone())
}

fn legacy_reach(lines: &[String], first: usize) -> usize {
    let mut last = first;
    let mut size = lines.get(first).map_or(0, String::len);
    for (offset, line) in lines.iter().enumerate().skip(first.saturating_add(1)) {
        let grown = size.saturating_add(1).saturating_add(line.len());
        if grown > LEGACY_FRAME {
            break;
        }
        last = offset;
        size = grown;
    }
    last
}

fn push_frames(
    lines: &[String],
    start_row: u32,
    frames: &mut Vec<u8>,
    index: &mut Vec<u8>,
) -> Result<u32, Box<dyn std::error::Error>> {
    let mut rows = start_row;
    let mut first = 0_usize;
    while first < lines.len() {
        let last = legacy_reach(lines, first);
        let raw = lines.get(first..=last).ok_or("lines")?.join("\n");
        let packed = legacy_squeezed(raw.as_bytes());
        let mut row = Writer::default();
        row.long(u64::try_from(frames.len())?);
        row.raw(&u32::try_from(packed.len())?.to_le_bytes());
        row.raw(&u32::try_from(raw.len())?.to_le_bytes());
        row.raw(&u32::try_from(first.saturating_add(1))?.to_le_bytes());
        row.raw(&u32::try_from(last.saturating_sub(first).saturating_add(1))?.to_le_bytes());
        index.extend_from_slice(&row.finish());
        frames.extend_from_slice(&packed);
        rows = rows.saturating_add(1);
        first = last.saturating_add(1);
    }
    Ok(rows)
}

fn push_content(content: &Content, start_row: u32, marks: u64, contents: &mut Vec<u8>) {
    let mut row = Writer::default();
    row.raw(content.hash.bytes());
    row.raw(&content.lines.to_le_bytes());
    row.raw(&start_row.to_le_bytes());
    row.long(marks);
    row.long(content.fields.start);
    contents.extend_from_slice(&row.finish());
}

fn encoded_legacy(content: &Content, texts: &Texts, io: Io<'_>) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let marks = texts.marks(io, content)?;
    let mut to = Writer::default();
    for mark in &marks {
        to.byte(mark.block.kind.tag());
        to.number(u64::from(mark.block.first_line));
        to.number(u64::from(mark.block.last_line));
        to.text(&mark.title);
    }
    Ok(to.finish())
}

fn legacy_sections(rig: &Rig, id: u64) -> Result<SectionList, Box<dyn std::error::Error>> {
    let path = text_path(id).to_string_lossy().into_owned();
    let sound = rig.sections(&path, &TEXT_TAGS)?;
    let texts = Texts::open(rig.io(), Path::new(&path))?;
    let io = rig.io();
    let count = texts.hashes().count();
    let fields = section(&sound, "fields");
    let (mut frames, mut index, mut contents, mut marks) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut rows = 0_u32;
    for number in 0..count {
        let content = texts.content(io, number)?.ok_or("content")?;
        let lines = texts.lines(io, number, 1, content.lines)?;
        let start_row = rows;
        rows = push_frames(&lines, start_row, &mut frames, &mut index)?;
        let mark_start = u64::try_from(marks.len())?;
        marks.extend(encoded_legacy(&content, &texts, io)?);
        push_content(&content, start_row, mark_start, &mut contents);
    }
    let mut sentinel = Writer::default();
    sentinel.raw(&[0_u8; 32]);
    sentinel.raw(&0_u32.to_le_bytes());
    sentinel.raw(&rows.to_le_bytes());
    sentinel.long(u64::try_from(marks.len())?);
    sentinel.long(u64::try_from(fields.len())?);
    contents.extend_from_slice(&sentinel.finish());
    let mut counted = Writer::default();
    counted.number(u64::from(count));
    counted.number(u64::from(rows));
    let counts = counted.finish();
    let mut out = sound;
    for (tag, bytes) in &mut out {
        match tag.as_str() {
            "counts" => bytes.clone_from(&counts),
            "contents" => bytes.clone_from(&contents),
            "frame-index" => bytes.clone_from(&index),
            "frames" => bytes.clone_from(&frames),
            "marks" => bytes.clone_from(&marks),
            _ => {}
        }
    }
    Ok(out)
}

fn legacy_long() -> String {
    let mut text = String::new();
    for number in 1..=600 {
        writeln!(text, "{number:06} {}", "y".repeat(80)).ok();
    }
    text.strip_suffix('\n').unwrap_or(&text).to_owned()
}

fn patched(sound: &SectionList, tag: &str, edit: impl Fn(&mut Vec<u8>)) -> SectionList {
    let mut sections = sound.clone();
    sections.iter_mut().filter(|(name, _)| name == tag).for_each(|(_, bytes)| edit(bytes));
    sections
}

#[test]
fn a_legacy_text_file_is_read_line_for_line() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let note = "Top\nfirst\n\nsecond";
    let long = legacy_long();
    let fields = [FieldValue { name: "kind".to_owned(), value: "note".to_owned() }];
    let drafts = vec![
        drafted(ContentHash::of(b"one"), plain(note), &fields, Policy::STANDARD),
        drafted(ContentHash::of(b"long"), plain(&long), &[], Policy::STANDARD),
        drafted(ContentHash::of(b"empty"), plain(""), &[], Policy::STANDARD),
    ];
    built(&collection, id, drafts)?;
    let legacy = legacy_sections(&rig, id)?;
    rig.written("legacy.text", &legacy)?;
    let texts = Texts::open(rig.io(), Path::new("legacy.text"))?;
    let io = rig.io();
    let first = texts.content(io, 0)?.ok_or("content")?;
    assert_eq!(texts.lines(io, 0, 1, first.lines)?, ["Top", "first", "", "second"]);
    assert_eq!(texts.raw(io, 0)?.text, note);
    let content = texts.content(io, 0)?.ok_or("content")?;
    assert_eq!(texts.fields(io, &content)?, fields);
    let long_content = texts.content(io, 1)?.ok_or("content")?;
    assert_eq!(long_content.lines, 600);
    assert_eq!(texts.raw(io, 1)?.text, long);
    assert_eq!(texts.lines(io, 1, 390, 410)?.len(), 21);
    assert_eq!(texts.lines(io, 1, 390, 410)?, long.split('\n').collect::<Vec<_>>().get(389..410).ok_or("span")?);
    let empty = texts.content(io, 2)?.ok_or("content")?;
    assert_eq!((empty.lines, texts.lines(io, 2, 1, 9)?.len()), (0, 0));
    assert_eq!(texts.raw(io, 2)?.text, "");
    Ok(())
}

#[test]
fn a_damaged_legacy_text_file_is_refused() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let long = legacy_long();
    built(&collection, id, vec![drafted(ContentHash::of(b"long"), plain(&long), &[], Policy::STANDARD)])?;
    let sound = legacy_sections(&rig, id)?;
    let cases = [
        ("counts", patched(&sound, "counts", |bytes| *bytes = vec![9])),
        ("frames", patched(&sound, "frames", |bytes| bytes.fill(0xff))),
        (
            "gap",
            patched(&sound, "frame-index", |bytes| {
                if let Some(line) = bytes.get_mut(16..20) {
                    line.copy_from_slice(&2_u32.to_le_bytes());
                }
            }),
        ),
        (
            "contents",
            patched(&sound, "contents", |bytes| {
                if let Some(place) = bytes.get_mut(40..48) {
                    place.copy_from_slice(&u64::MAX.to_le_bytes());
                }
            }),
        ),
    ];
    for (number, (name, sections)) in cases.into_iter().enumerate() {
        let broken = format!("bad-legacy-{number}");
        rig.written(&broken, &sections)?;
        let read = Texts::open(rig.io(), Path::new(&broken)).and_then(|texts| texts.lines(rig.io(), 0, 1, 1));
        assert_eq!(read.err(), Some(Failure::Damaged(broken.into())), "{name}");
    }
    let apart = patched(&sound, "frame-index", |bytes| {
        let second =
            bytes.get(24..32).and_then(|held| held.first_chunk::<8>()).map_or(0, |held| u64::from_le_bytes(*held));
        bytes.splice(24..32, second.saturating_add(1).to_le_bytes());
    });
    rig.written("apart-legacy", &apart)?;
    let texts = Texts::open(rig.io(), Path::new("apart-legacy"))?;
    assert_eq!(texts.raw(rig.io(), 0).err(), Some(Failure::Damaged("apart-legacy".into())));
    Ok(())
}

#[test]
fn an_older_store_is_read_as_it_is_and_merged_into_the_new_text_format() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["# One\nalpha\n", "beta\nsecond"])?;
    let before = rig.texts(made.id)?;
    let io = rig.io();
    let first = before.content(io, 0)?.ok_or("content")?;
    let expected = before.lines(io, 0, 1, first.lines)?;
    let legacy = legacy_sections(&rig, made.id)?;
    let borrowed: Vec<Tagged<'_>> = legacy.iter().map(|(tag, bytes)| Tagged { tag, bytes }).collect();
    rig.files.remove(&text_path(made.id))?;
    rig.files.write(&text_path(made.id), &packed(&borrowed).bytes)?;
    let old = Segment { text: imprint(rig.io(), &text_path(made.id))?, ..made };
    drop(collection);
    let manifest = Manifest {
        number: 1,
        source: "notes".to_owned(),
        next: 9,
        format: PRIOR,
        segments: vec![old],
        ..Manifest::default()
    };
    publish(rig.files.as_ref(), Path::new(FOLDER), &manifest)?;
    let reopened = rig.collection()?;
    let snapshot = reopened.snapshot();
    assert_eq!((snapshot.manifest().format, snapshot.parts().len()), (PRIOR, 1));
    let part = snapshot.parts().first().ok_or("part")?.clone();
    let texts = &part.opened.texts;
    assert_eq!(texts.lines(rig.io(), 0, 1, first.lines)?, expected);
    let target = Target { segment: reopened.fresh(), vectors: reopened.fresh() };
    let done = merged(&reopened, &[&part], target)?;
    let folder = Path::new(FOLDER);
    let rewritten = Texts::open(rig.io(), &folder.join(text_name(target.segment)))?;
    assert_eq!(rewritten.lines(rig.io(), 0, 1, first.lines)?, expected);
    let counts =
        section(&rig.sections(&folder.join(text_name(target.segment)).to_string_lossy(), &["counts"])?, "counts");
    assert_eq!(counts.last(), Some(&4), "the rewritten text file is in the current layout");
    let published = reopened.turn().publish(Manifest { segments: vec![done.segment], ..Manifest::default() })?;
    assert_eq!(published.manifest().format, FORMAT);
    Ok(())
}

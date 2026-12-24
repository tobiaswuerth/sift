use std::fmt::Write;
use std::path::PathBuf;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::framed::Frame;
use sift_index::segment::built;
use sift_index::texts::Texts;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_testkit::kit::drafted;

use crate::rig::{Rig, SectionList, TEXT_TAGS, Tested, text_path};

const FRAME_ROW: usize = 28;

fn long() -> String {
    let mut long = String::new();
    for line in 1..=4000 {
        writeln!(long, "line {line} of the long text").ok();
    }
    long
}

fn even(count: usize) -> String {
    let line = "x".repeat(80);
    let mut text = String::new();
    for number in 1..=count {
        writeln!(text, "{number:06} {line}").ok();
    }
    text.strip_suffix('\n').unwrap_or(&text).to_owned()
}

fn made_sources(rig: &Rig, sources: &[&str]) -> Result<(u64, Texts), Box<dyn std::error::Error>> {
    let collection = rig.collection()?;
    let id = collection.fresh();
    let drafts = sources
        .iter()
        .enumerate()
        .map(|(number, text)| {
            drafted(ContentHash::of(format!("{number}:{text}").as_bytes()), plain(text), &[], Policy::STANDARD)
        })
        .collect();
    built(&collection, id, drafts)?;
    Ok((id, rig.texts(id)?))
}

fn made(rig: &Rig, text: &str) -> Result<(u64, Texts), Failure> {
    let collection = rig.collection()?;
    let id = collection.fresh();
    built(&collection, id, vec![drafted(ContentHash::of(text.as_bytes()), plain(text), &[], Policy::STANDARD)])?;
    Ok((id, rig.texts(id)?))
}

fn sections(rig: &Rig, id: u64) -> Result<SectionList, Box<dyn std::error::Error>> {
    let path = text_path(id).to_string_lossy().into_owned();
    Ok(rig.sections(&path, &TEXT_TAGS)?)
}

fn frame_count(rig: &Rig, id: u64) -> Result<usize, Box<dyn std::error::Error>> {
    let index = sections(rig, id)?.into_iter().find(|(tag, _)| tag == "frame-index").map(|(_, bytes)| bytes);
    Ok(index.map_or(0, |bytes| bytes.len() / FRAME_ROW))
}

fn frame_at(rig: &Rig, id: u64, number: usize) -> Result<Frame, Box<dyn std::error::Error>> {
    let index = sections(rig, id)?
        .into_iter()
        .find(|(tag, _)| tag == "frame-index")
        .map(|(_, bytes)| bytes)
        .ok_or("frame index")?;
    let row = index.chunks(FRAME_ROW).nth(number).ok_or("row")?;
    let start = row.get(..8).and_then(|bytes| bytes.first_chunk::<8>()).map_or(0, |bytes| u64::from_le_bytes(*bytes));
    let packed =
        row.get(8..12).and_then(|bytes| bytes.first_chunk::<4>()).map_or(0, |bytes| u32::from_le_bytes(*bytes));
    let raw = row
        .get(12..16)
        .and_then(|bytes| bytes.first_chunk::<4>())
        .map_or(0, |bytes| u64::from(u32::from_le_bytes(*bytes)));
    let checksum =
        row.get(16..24).and_then(|bytes| bytes.first_chunk::<8>()).map_or(0, |bytes| u64::from_le_bytes(*bytes));
    let first_line =
        row.get(24..28).and_then(|bytes| bytes.first_chunk::<4>()).map_or(0, |bytes| u32::from_le_bytes(*bytes));
    Ok(Frame { bytes: start..start.saturating_add(u64::from(packed)), raw, checksum, first_line })
}

fn patched(
    rig: &Rig,
    id: u64,
    name: &str,
    tag: &str,
    edit: impl Fn(&mut Vec<u8>),
) -> Result<Texts, Box<dyn std::error::Error>> {
    let mut held = sections(rig, id)?;
    held.iter_mut().filter(|(held, _)| held == tag).for_each(|(_, bytes)| edit(bytes));
    rig.written(name, &held)?;
    Ok(Texts::open(rig.io(), &PathBuf::from(name))?)
}

fn spoiled(frame: &Frame) -> impl Fn(&mut Vec<u8>) + '_ {
    |bytes| {
        let range = usize::try_from(frame.bytes.start).unwrap_or(0)..usize::try_from(frame.bytes.end).unwrap_or(0);
        bytes.get_mut(range).into_iter().for_each(|spoilt| spoilt.fill(0xff));
    }
}

fn text_of(texts: &Texts, io: Io<'_>, number: u32) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let content = texts.content(io, number)?.ok_or("content")?;
    Ok(texts.lines(io, number, 1, content.lines)?)
}

#[test]
fn a_document_read_back_matches_its_source_line_for_line() -> Tested {
    let rig = Rig::new();
    let source = "first line\n\nthird line with unicode: \u{e9}\u{4e16}\nfourth line\nlast line without newline";
    let (_, texts) = made(&rig, source)?;
    let io = rig.io();
    let content = texts.content(io, 0)?.ok_or("content")?;
    assert_eq!(content.lines, 5);
    assert_eq!(texts.lines(io, 0, 1, content.lines)?, source.split('\n').collect::<Vec<_>>());
    assert_eq!(texts.raw(io, 0)?.text, source);
    assert_eq!(texts.lines(io, 0, 2, 4)?, ["", "third line with unicode: \u{e9}\u{4e16}", "fourth line"]);
    Ok(())
}

#[test]
fn frames_span_documents_and_a_document_may_be_longer_than_one_frame() -> Tested {
    let rig = Rig::new();
    let long = even(2000);
    let sources = ["short one\nshort two", "", long.as_str(), "tail document"];
    let (id, texts) = made_sources(&rig, &sources)?;
    let io = rig.io();
    let frames = frame_count(&rig, id)?;
    assert!(frames >= 2, "one long document spans several frames");
    assert!(frames < sources.len(), "frames span documents");
    let first = texts.content(io, 0)?.ok_or("content")?;
    let last_long = texts.content(io, 2)?.ok_or("content")?;
    assert_eq!(last_long.lines, 2000);
    assert!(last_long.frame > first.frame || last_long.offset > first.offset);
    for (number, source) in sources.iter().enumerate() {
        let content = texts.content(io, u32::try_from(number)?)?.ok_or("content")?;
        let expected: Vec<&str> = if source.is_empty() { Vec::new() } else { source.split('\n').collect() };
        assert_eq!(content.lines, u32::try_from(expected.len())?, "document {number}");
        assert_eq!(text_of(&texts, io, u32::try_from(number)?)?, expected, "document {number}");
        assert_eq!(texts.raw(io, u32::try_from(number)?)?.text, *source, "document {number}");
    }
    let empty = texts.content(io, 1)?.ok_or("content")?;
    assert_eq!((empty.lines, texts.lines(io, 1, 1, 9)?.len()), (0, 0));
    Ok(())
}

#[test]
fn a_span_that_crosses_two_frames_is_read_whole() -> Tested {
    let rig = Rig::new();
    let source = even(2000);
    let (id, texts) = made(&rig, &source)?;
    let io = rig.io();
    assert!(frame_count(&rig, id)? >= 2);
    let expected: Vec<&str> = source.split('\n').collect();
    let content = texts.content(io, 0)?.ok_or("content")?;
    assert_eq!(content.frame, 0);
    assert_eq!(texts.lines(io, 0, 1, content.lines)?, expected);
    assert_eq!(texts.lines(io, 0, 700, 1200)?, expected.get(699..1200).ok_or("span")?);
    Ok(())
}

#[test]
fn only_the_documents_in_the_frames_asked_for_are_read() -> Tested {
    let rig = Rig::new();
    let early = even(1200);
    let late = even(1200);
    let sources = [early.as_str(), late.as_str()];
    let (id, texts) = made_sources(&rig, &sources)?;
    let frames = frame_count(&rig, id)?;
    assert!(frames >= 3);
    let early_content = texts.content(rig.io(), 0)?.ok_or("content")?;
    let late_content = texts.content(rig.io(), 1)?.ok_or("content")?;
    assert!(late_content.frame > early_content.frame);
    let last_frame = frame_at(&rig, id, frames.saturating_sub(1))?;
    let later = patched(&rig, id, "later", "frames", spoiled(&last_frame))?;
    assert_eq!(later.lines(rig.io(), 0, 1, 1)?, ["000001 ".to_owned() + &"x".repeat(80)]);
    let last_late = late_content.lines;
    assert_eq!(later.lines(rig.io(), 1, last_late, last_late), Err(Failure::Damaged(PathBuf::from("later"))));
    Ok(())
}

#[test]
fn offsets_beyond_four_gigabytes_are_not_cut_down_to_their_low_half() -> Tested {
    let rig = Rig::new();
    let (id, _) = made(&rig, &long())?;
    let beyond = u64::from(u32::MAX).saturating_add(1).to_le_bytes();
    let far_frame = patched(&rig, id, "far-frame", "frame-index", |bytes| {
        bytes.splice(0..8, beyond);
    })?;
    assert_eq!(far_frame.lines(rig.io(), 0, 1, 1), Err(Failure::Damaged(PathBuf::from("far-frame"))));
    let far_marks = patched(&rig, id, "far-marks", "contents", |bytes| {
        bytes.splice(44..52, beyond);
    })?;
    assert_eq!(far_marks.content(rig.io(), 0), Err(Failure::Damaged(PathBuf::from("far-marks"))));
    Ok(())
}

#[test]
fn a_content_point_or_frame_table_that_does_not_fit_is_damaged() -> Tested {
    let rig = Rig::new();
    let (id, _) = made(&rig, "alpha\nbeta")?;
    let far_offset = patched(&rig, id, "far-offset", "contents", |bytes| {
        bytes.splice(40..44, u32::MAX.to_le_bytes());
    })?;
    assert_eq!(far_offset.lines(rig.io(), 0, 1, 1), Err(Failure::Damaged(PathBuf::from("far-offset"))));
    let past_frame = patched(&rig, id, "past-frame", "contents", |bytes| {
        bytes.splice(36..40, 1_u32.to_le_bytes());
    })?;
    assert_eq!(past_frame.lines(rig.io(), 0, 1, 1), Err(Failure::Damaged(PathBuf::from("past-frame"))));
    let (long_id, _) = made(&rig, &even(2000))?;
    let count = frame_count(&rig, long_id)?;
    let mut sections = sections(&rig, long_id)?;
    let start = count.saturating_sub(1).saturating_mul(FRAME_ROW).saturating_add(8);
    if let Some(held) = sections
        .iter_mut()
        .find(|(tag, _)| tag == "frame-index")
        .and_then(|(_, bytes)| bytes.get_mut(start..start.saturating_add(4)))
        .and_then(|bytes| bytes.first_chunk_mut::<4>())
    {
        let packed = u32::from_le_bytes(*held).saturating_sub(1);
        *held = packed.to_le_bytes();
    }
    rig.written("short-frames", &sections)?;
    let short = Texts::open(rig.io(), &PathBuf::from("short-frames"))?;
    assert_eq!(short.lines(rig.io(), 0, 1, 2000), Err(Failure::Damaged(PathBuf::from("short-frames"))));
    Ok(())
}

fn renumbered(rig: &Rig, id: u64, name: &str, lines: &[u32]) -> Result<Texts, Box<dyn std::error::Error>> {
    patched(rig, id, name, "frame-index", |bytes| {
        for (row, line) in bytes.chunks_mut(FRAME_ROW).zip(lines) {
            row.iter_mut().skip(24).zip(line.to_le_bytes()).for_each(|(held, byte)| *held = byte);
        }
    })
}

#[test]
fn a_frame_names_its_first_line_and_one_that_names_another_is_damaged() -> Tested {
    let rig = Rig::new();
    let (id, _) = made(&rig, &even(2_000))?;
    let firsts = (0..3).map(|number| Ok(frame_at(&rig, id, number)?.first_line));
    let firsts = firsts.collect::<Result<Vec<u32>, Box<dyn std::error::Error>>>()?;
    let [first, second, third] = *firsts else { return Err("three frames".into()) };
    assert_eq!((first, second, third), (1, 745, 1_489));
    let io = rig.io();
    let line = |texts: &Texts, number: u32| texts.lines(io, 0, number, number).map(|lines| lines.concat());
    let late = renumbered(&rig, id, "late", &[first, second + 1, third])?;
    assert_eq!(line(&late, second - 1)?, format!("{:06} {}", second - 1, "x".repeat(80)));
    assert_eq!(line(&late, second), Err(Failure::Damaged(PathBuf::from("late"))));
    assert_eq!(late.lines(io, 0, 1, second), Err(Failure::Damaged(PathBuf::from("late"))));
    let far = renumbered(&rig, id, "far", &[first, second, second + 1])?;
    assert_eq!(line(&far, 2_000), Err(Failure::Damaged(PathBuf::from("far"))));
    Ok(())
}

#[test]
fn a_frame_that_begins_out_of_turn_is_damaged_when_a_line_is_looked_up_past_it() -> Tested {
    let rig = Rig::new();
    let (id, texts) = made(&rig, &even(2_900))?;
    let io = rig.io();
    assert_eq!((frame_count(&rig, id)?, frame_at(&rig, id, 3)?.first_line), (4, 2_233));
    assert_eq!(texts.lines(io, 0, 800, 800)?.concat(), format!("{:06} {}", 800, "x".repeat(80)));
    let forged = [
        ("before the frame ahead of it", [1, 745, 1_489, 1_200], 2_000),
        ("with the frame ahead of it", [1, 745, 1_489, 1_489], 2_000),
        ("with the text itself", [1, 1, 1_489, 2_233], 10),
        ("past the frame behind it", [1, 1_500, 1_489, 2_233], 10),
        ("with the frame behind it", [1, 1_489, 1_489, 2_233], 10),
        ("past the end of the text", [1, 745, 1_489, 2_901], 2_000),
    ];
    for (number, (begins, firsts, line)) in forged.iter().enumerate() {
        let name = format!("forged-{number}");
        let held = renumbered(&rig, id, &name, firsts)?;
        assert_eq!(held.lines(io, 0, *line, *line), Err(Failure::Damaged(PathBuf::from(name))), "{begins}");
    }
    Ok(())
}

#[test]
fn damage_at_any_byte_of_the_frames_section_is_refused() -> Tested {
    let rig = Rig::new();
    let source = even(600);
    let (id, texts) = made(&rig, &source)?;
    let sound = sections(&rig, id)?;
    let frames = sound.iter().find(|(tag, _)| tag == "frames").map(|(_, bytes)| bytes.clone()).ok_or("frames")?;
    let io = rig.io();
    let content = texts.content(io, 0)?.ok_or("content")?;
    assert_eq!(texts.lines(io, 0, 1, content.lines)?.len(), usize::try_from(content.lines)?);
    for place in 0..frames.len() {
        let mut damaged = sound.clone();
        if let Some(byte) =
            damaged.iter_mut().find(|(tag, _)| tag == "frames").and_then(|(_, bytes)| bytes.get_mut(place))
        {
            *byte ^= 0x80;
        }
        let broken = format!("broken-frames-{place}");
        rig.written(&broken, &damaged)?;
        let opened = Texts::open(rig.io(), &PathBuf::from(&broken))?;
        assert_eq!(
            opened.lines(rig.io(), 0, 1, content.lines),
            Err(Failure::Damaged(PathBuf::from(&broken))),
            "byte {place}"
        );
    }
    Ok(())
}

#[test]
fn a_document_of_more_frames_than_the_cache_holds_still_reads_whole() -> Tested {
    let rig = Rig::new();
    let source = even(9000);
    let (id, texts) = made(&rig, &source)?;
    assert!(frame_count(&rig, id)? > 8);
    let io = rig.io();
    let content = texts.content(io, 0)?.ok_or("content")?;
    let expected: Vec<&str> = source.split('\n').collect();
    assert_eq!(texts.lines(io, 0, 1, content.lines)?, expected);
    assert_eq!(texts.lines(io, 0, 1, 50)?, expected.get(..50).ok_or("head")?);
    Ok(())
}

#[test]
fn a_text_is_cut_into_frames_that_stay_under_their_size_and_span_documents() -> Tested {
    let rig = Rig::new();
    let source = even(2000);
    let (id, texts) = made(&rig, &source)?;
    let frames = frame_count(&rig, id)?;
    assert_eq!(frames, 3);
    let io = rig.io();
    let content = texts.content(io, 0)?.ok_or("content")?;
    assert_eq!(texts.lines(io, 0, 1, content.lines)?.len(), 2000);
    let first = frame_at(&rig, id, 0)?;
    assert!(first.raw <= 64 << 10);
    assert!(first.bytes.end.saturating_sub(first.bytes.start) <= first.raw);
    Ok(())
}

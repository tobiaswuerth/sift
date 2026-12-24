use std::path::PathBuf;

use sift_index::frames::FRAME_TARGET;
use sift_index::texts::Texts;
use sift_store::failure::Failure;

use crate::rig::{Rig, TEXT_TAGS, Tested, segment, text_path};

const FRAME_ROW: usize = 28;
const CONTENT_ROW: usize = 60;
const FRAME_FIELD: usize = 36;
const OFFSET_FIELD: usize = 40;

struct Made {
    rig: Rig,
    path: String,
    texts: Texts,
}

fn made(sources: &[&str]) -> Result<Made, Failure> {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let built = segment(&collection, sources)?;
    let path = text_path(built.id).to_string_lossy().into_owned();
    let texts = rig.texts(built.id)?;
    Ok(Made { rig, path, texts })
}

impl Made {
    fn section(&self, tag: &str) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let sections = self.rig.sections(&self.path, &TEXT_TAGS)?;
        Ok(sections.into_iter().find(|(name, _)| name == tag).map(|(_, bytes)| bytes).ok_or("the section")?)
    }

    fn patched(&self, name: &str, tag: &str, place: usize, bytes: &[u8]) -> Result<Texts, Failure> {
        let mut sections = self.rig.sections(&self.path, &TEXT_TAGS)?;
        for (held, section) in &mut sections {
            if held == tag
                && let Some(slot) = section.get_mut(place..place.saturating_add(bytes.len()))
            {
                slot.copy_from_slice(bytes);
            }
        }
        self.rig.written(name, &sections)?;
        Texts::open(self.rig.io(), &PathBuf::from(name))
    }

    fn reads(&self, read: impl FnOnce(&Texts) -> Result<usize, Failure>) -> Result<[u64; 2], Failure> {
        let before = self.rig.files.faults.reads();
        let got = read(&self.texts)?;
        Ok([u64::try_from(got).unwrap_or(u64::MAX), self.rig.files.faults.reads().saturating_sub(before)])
    }
}

#[test]
fn a_text_whose_empty_first_line_ends_a_full_frame_is_read_back() -> Tested {
    let filler = "a".repeat(FRAME_TARGET - 1);
    let made = made(&[&filler, "\nsecond line"])?;
    let first = made.texts.lines(made.rig.io(), 0, 1, 1)?;
    assert_eq!(first.first().map(String::len), Some(FRAME_TARGET - 1));
    assert_eq!(made.texts.lines(made.rig.io(), 1, 1, 2)?, ["", "second line"]);
    assert_eq!(made.section("frame-index")?.len(), 2 * FRAME_ROW);
    Ok(())
}

#[test]
fn lines_fill_a_frame_up_to_its_target_and_the_first_byte_beyond_begins_the_next() -> Tested {
    let most = "a".repeat(FRAME_TARGET - 2);
    let exact = made(&[&format!("{most}\nb")])?;
    assert_eq!(exact.section("frame-index")?.len(), FRAME_ROW);
    assert_eq!(exact.texts.lines(exact.rig.io(), 0, 2, 2)?, ["b"]);
    let beyond = made(&[&format!("{most}\nbb")])?;
    assert_eq!(beyond.section("frame-index")?.len(), 2 * FRAME_ROW);
    assert_eq!(beyond.texts.lines(beyond.rig.io(), 0, 2, 2)?, ["bb"]);
    Ok(())
}

#[test]
fn a_mark_that_begins_at_line_zero_or_ends_before_it_begins_is_damaged() -> Tested {
    let made = made(&["# Top\nfirst\n\n## Inner\nsecond\n"])?;
    let io = made.rig.io();
    let content = made.texts.content(io, 0)?.ok_or("the content")?;
    let sound: Vec<[u32; 2]> =
        made.texts.marks(io, &content)?.iter().map(|mark| [mark.block.first_line, mark.block.last_line]).collect();
    assert_eq!(sound.first(), Some(&[1, 1]));
    for (name, lines) in [("line-zero", [0_u8, 1]), ("backwards", [3, 2])] {
        let texts = made.patched(name, "marks", 1, &lines)?;
        let held = texts.content(io, 0)?.ok_or("the content")?;
        assert_eq!(texts.marks(io, &held).map(|marks| marks.len()), Err(Failure::Damaged(name.into())), "{name}");
    }
    Ok(())
}

#[test]
fn a_content_that_begins_after_the_next_one_in_its_frame_or_in_a_later_frame_is_damaged() -> Tested {
    let made = made(&["one", "two"])?;
    let io = made.rig.io();
    assert_eq!(made.texts.content(io, 0)?.map(|content| content.offset), Some(0));
    assert_eq!(made.texts.content(io, 1)?.map(|content| content.offset), Some(4));
    for (name, field) in [("offset", OFFSET_FIELD), ("frame", FRAME_FIELD)] {
        let texts = made.patched(name, "contents", field, &9_u32.to_le_bytes())?;
        let read = texts.content(io, 0).map(|content| content.map(|content| content.lines));
        assert_eq!(read, Err(Failure::Damaged(name.into())), "{name}");
    }
    let later = made.patched("sound", "contents", CONTENT_ROW + OFFSET_FIELD, &4_u32.to_le_bytes())?;
    assert_eq!(later.content(io, 0)?.map(|content| content.lines), Some(1));
    Ok(())
}

#[test]
fn a_first_frame_that_does_not_begin_its_section_is_damaged_though_it_is_whole() -> Tested {
    let made = made(&["one\ntwo"])?;
    let mut sections = made.rig.sections(&made.path, &TEXT_TAGS)?;
    for (tag, bytes) in &mut sections {
        match tag.as_str() {
            "frames" => bytes.insert(0, 0),
            "frame-index" => bytes.splice(0..8, 1_u64.to_le_bytes()).for_each(drop),
            _ => {}
        }
    }
    made.rig.written("shifted", &sections)?;
    let shifted = Texts::open(made.rig.io(), &PathBuf::from("shifted"))?;
    assert_eq!(made.texts.lines(made.rig.io(), 0, 1, 2)?, ["one", "two"]);
    assert_eq!(shifted.lines(made.rig.io(), 0, 1, 2), Err(Failure::Damaged("shifted".into())));
    Ok(())
}

#[test]
fn lines_past_the_end_or_of_an_empty_span_are_answered_without_reading_a_frame() -> Tested {
    let made = made(&["one\ntwo"])?;
    let io = made.rig.io();
    let found = made.reads(|texts| Ok(usize::from(texts.content(io, 0)?.is_some())))?;
    assert_eq!(made.reads(|texts| texts.lines(io, 0, 3, 9).map(|lines| lines.len()))?, [0, found[1]]);
    assert_eq!(made.reads(|texts| texts.lines(io, 0, 2, 1).map(|lines| lines.len()))?, [0, found[1]]);
    assert_eq!(made.reads(|texts| texts.lines(io, 0, 2, 2).map(|lines| lines.len()))?, [1, found[1] + 2]);
    Ok(())
}

#[test]
fn a_frame_read_before_is_kept_while_other_frames_are_read() -> Tested {
    let (one, two) = ("a".repeat(40_000), "b".repeat(40_000));
    let made = made(&[&one, &two])?;
    let io = made.rig.io();
    assert_eq!(made.section("frame-index")?.len(), 2 * FRAME_ROW);
    let read = |content: u32| made.reads(|texts| texts.lines(io, content, 1, 1).map(|lines| lines.len()));
    let cold = [read(0)?, read(1)?];
    let warm = [read(0)?, read(1)?];
    assert_eq!(cold, [[1, 3], [1, 3]]);
    assert_eq!(warm, [[1, 2], [1, 2]]);
    Ok(())
}

#[test]
fn the_lines_of_a_text_the_file_does_not_hold_are_damage_and_no_empty_answer() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let made = segment(&collection, &["alpha", "beta"])?;
    let texts = rig.texts(made.id)?;
    assert_eq!(texts.lines(rig.io(), 1, 1, 9)?, ["beta"]);
    assert_eq!(texts.lines(rig.io(), 2, 1, 9), Err(Failure::Damaged(text_path(made.id))));
    Ok(())
}

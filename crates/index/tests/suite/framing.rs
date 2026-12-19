use std::fmt::Write;
use std::path::PathBuf;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::segment::built;
use sift_index::texts::{Frame, Texts};
use sift_store::failure::Failure;
use sift_testkit::kit::drafted;

use crate::rig::{Rig, TEXT_TAGS, Tested, text_path};

fn long() -> String {
    let mut long = String::new();
    for line in 1..=4000 {
        writeln!(long, "line {line} of the long text").ok();
    }
    long
}

fn made(rig: &Rig, text: &str) -> Result<(u64, Texts), Failure> {
    let collection = rig.collection()?;
    let id = collection.fresh();
    built(&collection, id, vec![drafted(ContentHash::of(text.as_bytes()), plain(text), &[], Policy::STANDARD)])?;
    Ok((id, rig.texts(id)?))
}

fn frames_of(rig: &Rig, text: &str) -> Result<Vec<(u32, u32)>, Failure> {
    let (_, texts) = made(rig, text)?;
    Ok(texts.raw(rig.io(), 0)?.frames.iter().map(|frame| (frame.first_line, frame.lines)).collect())
}

fn patched(
    rig: &Rig,
    id: u64,
    name: &str,
    tag: &str,
    edit: impl Fn(&mut Vec<u8>),
) -> Result<Texts, Box<dyn std::error::Error>> {
    let path = text_path(id).to_string_lossy().into_owned();
    let mut sections = rig.sections(&path, &TEXT_TAGS)?;
    sections.iter_mut().filter(|(held, _)| held == tag).for_each(|(_, bytes)| edit(bytes));
    rig.written(name, &sections)?;
    Ok(Texts::open(rig.io(), &PathBuf::from(name))?)
}

fn spoiled(frame: &Frame) -> impl Fn(&mut Vec<u8>) + '_ {
    |bytes| {
        let range = usize::try_from(frame.bytes.start).unwrap_or(0)..usize::try_from(frame.bytes.end).unwrap_or(0);
        bytes.get_mut(range).into_iter().for_each(|spoilt| spoilt.fill(0xff));
    }
}

#[test]
fn only_the_frames_that_overlap_the_lines_asked_for_are_read() -> Tested {
    let rig = Rig::new();
    let (id, texts) = made(&rig, &long())?;
    let frames = texts.raw(rig.io(), 0)?.frames;
    let (first, second) = (frames.first().ok_or("frame")?, frames.get(1).ok_or("frame")?);
    let later = patched(&rig, id, "later", "frames", spoiled(second))?;
    assert_eq!(later.lines(rig.io(), 0, 1, 1)?, ["line 1 of the long text"]);
    assert_eq!(later.lines(rig.io(), 0, 1, first.lines)?.len(), usize::try_from(first.lines)?);
    let earlier = patched(&rig, id, "earlier", "frames", spoiled(first))?;
    let line = second.first_line;
    assert_eq!(earlier.lines(rig.io(), 0, line, line)?, [format!("line {line} of the long text")]);
    assert_eq!(earlier.lines(rig.io(), 0, 1, 1), Err(Failure::Damaged(PathBuf::from("earlier"))));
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
        bytes.splice(40..48, beyond);
    })?;
    assert_eq!(far_marks.content(rig.io(), 0), Err(Failure::Damaged(PathBuf::from("far-marks"))));
    Ok(())
}

#[test]
fn a_text_is_cut_into_frames_that_end_with_its_last_line_and_stay_under_their_size() -> Tested {
    let rig = Rig::new();
    assert_eq!(frames_of(&rig, "one\ntwo\nthree\nfour\nfive")?, [(1, 5)]);
    let lines = "x".repeat(63);
    let even = vec![lines.as_str(); 1000].join("\n");
    assert_eq!(frames_of(&rig, &even)?, [(1, 512), (513, 488)]);
    Ok(())
}

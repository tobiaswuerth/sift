use std::fmt::Write;
use std::io::Read;
use std::path::{Path, PathBuf};

use sift_core::fields::FieldValue;
use sift_core::hash::{ContentHash, checksum};
use sift_core::markup::{markdown, plain};
use sift_core::passages::Policy;
use sift_core::place::Place;
use sift_core::text::{Block, Kind};
use sift_core::wire::Writer;
use sift_index::rows::Span;
use sift_index::segment::built;
use sift_index::texts::Texts;
use sift_store::failure::Failure;
use sift_testkit::kit::drafted;

use crate::rig::{Rig, Tested, text_path};

fn long() -> String {
    let mut long = String::new();
    for line in 1..=4000 {
        writeln!(long, "line {line} of the long text").ok();
    }
    long
}

fn written(rig: &Rig) -> Result<(u64, Texts), Failure> {
    let collection = rig.collection()?;
    let id = collection.fresh();
    let drafts = vec![
        drafted(ContentHash::of(b"note"), markdown("# Top\nfirst\n\n## Inner\nsecond\n"), &[], Policy::STANDARD),
        drafted(ContentHash::of(b"empty"), plain(""), &[], Policy::STANDARD),
        drafted(ContentHash::of(b"long"), plain(&long()), &[], Policy::STANDARD),
    ];
    built(&collection, id, drafts)?;
    Ok((id, rig.texts(id)?))
}

fn damaged(id: u64) -> Failure {
    Failure::Damaged(text_path(id))
}

#[test]
fn texts_are_found_by_their_hash_and_know_their_headings() -> Tested {
    let rig = Rig::new();
    let (id, texts) = written(&rig)?;
    let io = rig.io();
    assert_eq!(texts.hashes().count(), 3);
    assert_eq!(texts.hashes().find(io, ContentHash::of(b"long").bytes())?, Some(2));
    assert_eq!(texts.hashes().find(io, ContentHash::of(b"absent").bytes())?, None);
    let hash = |number| texts.content(io, number).map(|content| content.map(|held| held.hash));
    assert_eq!((hash(0)?, hash(3)?), (Some(ContentHash::of(b"note")), None));
    let length = |number| texts.content(io, number).map(|content| content.map(|held| held.lines));
    assert_eq!((length(0)?, length(1)?, length(2)?, length(3)?), (Some(5), Some(0), Some(4000), None));
    let content = texts.content(io, 0)?.ok_or("content")?;
    let kinds: Vec<Kind> = texts.marks(io, &content)?.iter().map(|mark| mark.block.kind).collect();
    assert_eq!(kinds, [Kind::Heading(1), Kind::Paragraph, Kind::Heading(2), Kind::Paragraph]);
    assert_eq!(texts.marks(io, &texts.content(io, 1)?.ok_or("content")?)?, Vec::new());
    assert_eq!(texts.under(io, 0, 5)?, ["Top", "Inner"]);
    assert_eq!(texts.under(io, 0, 2)?, ["Top"]);
    assert_eq!(texts.under(io, 2, 5)?.len(), 0);
    assert_eq!(texts.unders(io, 0, &[2, 5])?, [vec!["Top"], vec!["Top", "Inner"]]);
    assert_eq!(texts.unders(io, 9, &[1]), Err(damaged(id)));
    Ok(())
}

#[test]
fn texts_are_read_back_by_lines() -> Tested {
    let rig = Rig::new();
    let (_, texts) = written(&rig)?;
    let io = rig.io();
    assert_eq!(texts.lines(io, 0, 1, 99)?, ["# Top", "first", "", "## Inner", "second"]);
    assert_eq!(texts.lines(io, 0, 2, 2)?, ["first"]);
    assert_eq!(
        texts.lines(io, 2, 1499, 1501)?.join("|"),
        (1499..=1501).map(|line| format!("line {line} of the long text")).collect::<Vec<_>>().join("|")
    );
    assert_eq!(texts.lines(io, 2, 4000, 4000)?, ["line 4000 of the long text"]);
    assert_eq!(texts.lines(io, 2, 1, 4000)?.len(), 4000);
    assert_eq!(texts.lines(io, 1, 1, 9)?.len(), 0);
    assert_eq!(texts.lines(io, 7, 1, 9)?.len(), 0);
    assert_eq!(texts.lines(io, 0, 6, 9)?.len(), 0);
    Ok(())
}

#[test]
fn a_passage_is_read_back_from_where_it_starts_to_where_it_ends_inside_its_lines() -> Tested {
    let rig = Rig::new();
    let (id, texts) = written(&rig)?;
    let io = rig.io();
    let place = |first_line, last_line, from, to| Span { content: 0, first_line, last_line, from, to };
    assert_eq!(texts.passage(io, place(2, 2, 1, 4))?, "irs");
    assert_eq!(texts.passage(io, place(1, 2, 2, 5))?, "Top\nfirst");
    assert_eq!(texts.passage(io, place(4, 5, 3, 0))?, "Inner\n");
    let refused = Err(damaged(id));
    assert_eq!(texts.passage(io, place(2, 2, 0, 9)), refused);
    assert_eq!(texts.passage(io, place(2, 2, 6, 5)), refused);
    assert_eq!(texts.passage(io, Span { content: 1, ..place(1, 1, 0, 0) }), refused);
    assert_eq!(texts.passage(io, place(5, 6, 0, 0)), refused);
    assert_eq!(texts.passage(io, place(3, 2, 0, 0)), refused);
    assert_eq!(texts.raw(io, 9).err(), Some(damaged(id)));
    Ok(())
}

#[test]
fn an_independent_decoder_reads_every_frame_the_store_writes() -> Tested {
    let rig = Rig::new();
    let (id, _) = written(&rig)?;
    let path = text_path(id);
    let sections = rig.sections(&path.to_string_lossy(), &["frame-index", "frames"])?;
    let held =
        |tag: &str| sections.iter().find(|(name, _)| name == tag).map(|(_, bytes)| bytes.as_slice()).ok_or("section");
    let index = held("frame-index")?;
    let frames = held("frames")?;
    assert_eq!(index.len() % 28, 0);
    assert!(index.len() / 28 >= 2);
    for row in index.as_chunks::<28>().0 {
        let start = u64::from_le_bytes(row.get(0..8).ok_or("start")?.try_into()?);
        let packed = u32::from_le_bytes(row.get(8..12).ok_or("packed")?.try_into()?);
        let raw = u32::from_le_bytes(row.get(12..16).ok_or("raw")?.try_into()?);
        let sum = u64::from_le_bytes(row.get(16..24).ok_or("sum")?.try_into()?);
        let begin = usize::try_from(start)?;
        let end = begin.checked_add(usize::try_from(packed)?).ok_or("end")?;
        let frame = frames.get(begin..end).ok_or("frame")?;
        assert_eq!(checksum(frame), sum);
        let mut stream = ruzstd::decoding::StreamingDecoder::new(frame)?;
        let mut plain = Vec::new();
        stream.read_to_end(&mut plain)?;
        assert_eq!(plain.len(), usize::try_from(raw)?);
        std::str::from_utf8(&plain)?;
    }
    Ok(())
}

#[test]
fn a_text_file_whose_lists_do_not_hold_is_damaged() -> Tested {
    let rig = Rig::new();
    let (id, _) = written(&rig)?;
    let path = text_path(id).to_string_lossy().into_owned();
    let sound = rig.sections(&path, &crate::rig::TEXT_TAGS)?;
    let mut counted = Writer::default();
    counted.number(1);
    counted.number(0);
    let mut old_version = Writer::default();
    old_version.number(3);
    old_version.number(2);
    old_version.byte(3);
    let replaced = |tag: &str, bytes: Vec<u8>| -> Vec<(String, Vec<u8>)> {
        sound
            .iter()
            .map(|(name, held)| (name.clone(), if name == tag { bytes.clone() } else { held.clone() }))
            .collect()
    };
    let cases = [
        ("counts", replaced("counts", vec![1])),
        ("more contents than counted", replaced("counts", counted.finish())),
        ("older layout counts", replaced("counts", old_version.finish())),
        ("stray content", replaced("contents", vec![0; 3])),
        ("stray frame", replaced("frame-index", vec![0])),
        ("missing contents", sound.iter().filter(|(tag, _)| tag != "contents").cloned().collect()),
    ];
    for (case, sections) in cases {
        let broken = format!("broken-{}", case.replace(' ', "-"));
        rig.written(&broken, &sections)?;
        let opened = Texts::open(rig.io(), &PathBuf::from(&broken));
        assert_eq!(opened.err(), Some(Failure::Damaged(PathBuf::from(&broken))), "{case}");
    }
    Ok(())
}

fn fitted(mut bytes: Vec<u8>, length: usize) -> Vec<u8> {
    bytes.resize(length, 0);
    bytes
}

#[test]
fn marks_keep_whether_a_model_read_them_and_their_place() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let converted = plain("# Top\n\nfirst\n\nsecond").blocked(vec![
        Block { kind: Kind::Heading(1), first_line: 1, last_line: 1, place: Some(Place::Page(1)), marked: true },
        Block { kind: Kind::Paragraph, first_line: 3, last_line: 3, place: Some(Place::Page(2)), marked: false },
        Block { kind: Kind::Paragraph, first_line: 5, last_line: 5, place: None, marked: true },
    ]);
    built(&collection, id, vec![drafted(ContentHash::of(b"marked"), converted, &[], Policy::STANDARD)])?;
    let texts = rig.texts(id)?;
    let io = rig.io();
    let content = texts.content(io, 0)?.ok_or("content")?;
    let marks = texts.marks(io, &content)?;
    let kept: Vec<(bool, Option<Place>)> =
        marks.iter().map(|mark| (mark.block.marked, mark.block.place.clone())).collect();
    assert_eq!(kept, [(true, Some(Place::Page(1))), (false, Some(Place::Page(2))), (true, None)]);
    Ok(())
}

#[test]
fn an_older_marks_version_is_refused_as_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let converted = plain("# Top\n\nfirst").blocked(vec![
        Block { kind: Kind::Heading(1), first_line: 1, last_line: 1, place: Some(Place::Page(1)), marked: true },
        Block { kind: Kind::Paragraph, first_line: 3, last_line: 3, place: None, marked: false },
    ]);
    built(&collection, id, vec![drafted(ContentHash::of(b"marked"), converted, &[], Policy::STANDARD)])?;
    let path = text_path(id).to_string_lossy().into_owned();
    let sound = rig.sections(&path, &crate::rig::TEXT_TAGS)?;
    for version in [1_u8, 2, 3] {
        let replaced: Vec<(String, Vec<u8>)> = sound
            .iter()
            .map(|(tag, held)| {
                let mut bytes = held.clone();
                if tag == "counts"
                    && let Some(last) = bytes.last_mut()
                {
                    *last = version;
                }
                (tag.clone(), bytes)
            })
            .collect();
        let broken = format!("version-{version}.text");
        rig.written(&broken, &replaced)?;
        assert_eq!(Texts::open(rig.io(), Path::new(&broken)).err(), Some(Failure::Damaged(broken.into())));
    }
    Ok(())
}

#[test]
fn a_text_file_whose_frames_or_marks_do_not_decode_is_damaged_when_read() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let fields = [FieldValue { name: "kind".to_owned(), value: "note".to_owned() }];
    built(
        &collection,
        id,
        vec![drafted(ContentHash::of(b"a"), markdown("# Top\nfirst\n"), &fields, Policy::STANDARD)],
    )?;
    let path = text_path(id).to_string_lossy().into_owned();
    let sound = rig.sections(&path, &crate::rig::TEXT_TAGS)?;
    let length = |tag: &str| sound.iter().find(|(name, _)| name == tag).map_or(0, |(_, held)| held.len());
    let mut titled = Writer::default();
    titled.byte(Kind::Heading(1).tag());
    titled.number(1);
    titled.number(1);
    titled.raw(&[2, 0xff, 0xfe]);
    let mut shifted = Writer::default();
    shifted.long(u64::MAX);
    shifted.raw(&1_u32.to_le_bytes());
    shifted.raw(&1_u32.to_le_bytes());
    shifted.long(0);
    shifted.raw(&1_u32.to_le_bytes());
    let cases = [
        ("frames", "frames", vec![0xff; length("frames")]),
        ("mark kind", "marks", vec![9; length("marks")]),
        ("mark title", "marks", fitted(titled.finish(), length("marks"))),
        ("field", "fields", vec![0xff; length("fields")]),
        ("frame end", "frame-index", shifted.finish()),
    ];
    for (case, tag, bytes) in cases {
        let broken = format!("broken-{}", case.replace(' ', "-"));
        let sections: Vec<(String, Vec<u8>)> = sound
            .iter()
            .map(|(name, held)| (name.clone(), if name == tag { bytes.clone() } else { held.clone() }))
            .collect();
        rig.written(&broken, &sections)?;
        let texts = Texts::open(rig.io(), &PathBuf::from(&broken))?;
        let content = texts.content(rig.io(), 0)?.ok_or("content")?;
        let read = texts
            .lines(rig.io(), 0, 1, 2)
            .and_then(|_| texts.marks(rig.io(), &content))
            .and_then(|_| texts.fields(rig.io(), &content));
        assert_eq!(read.err(), Some(Failure::Damaged(PathBuf::from(&broken))), "{case}");
    }
    Ok(())
}

#[test]
fn frames_whose_checksum_holds_but_zstd_or_utf8_does_not_are_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    built(&collection, id, vec![drafted(ContentHash::of(b"a"), plain("first second"), &[], Policy::STANDARD)])?;
    let path = text_path(id).to_string_lossy().into_owned();
    let sound = rig.sections(&path, &crate::rig::TEXT_TAGS)?;
    let raw = 2_u32;
    let cases = [vec![0xff, 0xff], sift_index::frames::squeezed(&[0xff, 0xfe])?];
    for (index, frame) in cases.into_iter().enumerate() {
        let mut row = Writer::default();
        row.long(0);
        row.raw(&u32::try_from(frame.len())?.to_le_bytes());
        row.raw(&raw.to_le_bytes());
        row.long(checksum(&frame));
        row.raw(&1_u32.to_le_bytes());
        let index_bytes = row.finish();
        let sections: Vec<(String, Vec<u8>)> = sound
            .iter()
            .map(|(name, held)| {
                let bytes = match name.as_str() {
                    "frames" => frame.clone(),
                    "frame-index" => index_bytes.clone(),
                    _ => held.clone(),
                };
                (name.clone(), bytes)
            })
            .collect();
        let broken = format!("frame-damage-{index}.text");
        rig.written(&broken, &sections)?;
        let texts = Texts::open(rig.io(), &PathBuf::from(&broken))?;
        assert_eq!(
            texts.lines(rig.io(), 0, 1, 1).err(),
            Some(Failure::Damaged(PathBuf::from(&broken))),
            "case {index}"
        );
    }
    Ok(())
}

#[test]
fn a_mark_flag_other_than_clear_or_set_is_damaged_when_read() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    built(&collection, id, vec![drafted(ContentHash::of(b"a"), markdown("# Top\nfirst\n"), &[], Policy::STANDARD)])?;
    let path = text_path(id).to_string_lossy().into_owned();
    let sound = rig.sections(&path, &crate::rig::TEXT_TAGS)?;
    let length = sound.iter().find(|(tag, _)| tag == "marks").map_or(0, |(_, held)| held.len());
    let mut flagged = Writer::default();
    flagged.byte(Kind::Paragraph.tag());
    flagged.number(1);
    flagged.number(1);
    flagged.text("");
    flagged.byte(0);
    flagged.byte(2);
    let bytes = fitted(flagged.finish(), length);
    let sections: Vec<(String, Vec<u8>)> =
        sound.into_iter().map(|(tag, held)| (tag.clone(), if tag == "marks" { bytes.clone() } else { held })).collect();
    rig.written("flagged", &sections)?;
    let texts = Texts::open(rig.io(), &PathBuf::from("flagged"))?;
    let content = texts.content(rig.io(), 0)?.ok_or("content")?;
    assert_eq!(texts.marks(rig.io(), &content).err(), Some(Failure::Damaged(PathBuf::from("flagged"))));
    Ok(())
}

fn patched(sound: &[(String, Vec<u8>)], tag: &str, edit: impl Fn(&mut Vec<u8>)) -> Vec<(String, Vec<u8>)> {
    let mut sections = sound.to_vec();
    sections.iter_mut().filter(|(name, _)| name == tag).for_each(|(_, bytes)| edit(bytes));
    sections
}

#[test]
fn contents_out_of_order_or_frames_that_do_not_join_are_damaged() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let id = collection.fresh();
    let drafts = vec![drafted(ContentHash::of(b"long"), plain(&long()), &[], Policy::STANDARD)];
    built(&collection, id, drafts)?;
    let path = text_path(id).to_string_lossy().into_owned();
    let sound = rig.sections(&path, &crate::rig::TEXT_TAGS)?;
    let backwards = patched(&sound, "contents", |bytes| {
        bytes.splice(44..52, u64::MAX.to_le_bytes());
    });
    rig.written("backwards", &backwards)?;
    let texts = Texts::open(rig.io(), &PathBuf::from("backwards"))?;
    assert_eq!(texts.content(rig.io(), 0), Err(Failure::Damaged(PathBuf::from("backwards"))));
    let apart = patched(&sound, "frame-index", |bytes| {
        let second =
            bytes.get(28..36).and_then(|held| held.first_chunk::<8>()).map_or(0, |held| u64::from_le_bytes(*held));
        bytes.splice(28..36, second.saturating_add(1).to_le_bytes());
        let packed =
            bytes.get(36..40).and_then(|held| held.first_chunk::<4>()).map_or(1, |held| u32::from_le_bytes(*held));
        bytes.splice(36..40, packed.saturating_sub(1).to_le_bytes());
    });
    rig.written("apart", &apart)?;
    let joined = Texts::open(rig.io(), &PathBuf::from("apart"))?;
    assert_eq!(joined.raw(rig.io(), 0).err(), Some(Failure::Damaged(PathBuf::from("apart"))));
    Ok(())
}

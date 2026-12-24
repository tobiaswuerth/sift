use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::markup::plain;
use sift_core::passages::Policy;
use sift_index::segment::built;
use sift_index::snapshot::Opened;
use sift_store::cache::Cache;
use sift_store::container::{BLOCK, Container};
use sift_store::files::Io;
use sift_store::manifest::Manifest;
use sift_testkit::kit::drafted;
use sift_testkit::memory::bytes_read;
use sift_testkit::seeded::Seeded;

use crate::rig::{Rig, Tested, text_path};

const UNIT: usize = 256;
const LINES: usize = 5_600;
const LINE: usize = 100;

struct Passed {
    frames: u64,
    blocks: u64,
    read: u64,
    looks: u64,
    whole: bool,
}

fn opened(rig: &Rig, text: &str) -> Result<Arc<Opened>, Box<dyn std::error::Error>> {
    let collection = rig.collection()?;
    let draft = drafted(ContentHash::of(text.as_bytes()), plain(text), &[], Policy::STANDARD);
    let segments = vec![built(&collection, collection.fresh(), vec![draft])?];
    let published = collection.turn().publish(Manifest { segments, ..Manifest::default() })?;
    Ok(Arc::clone(&published.parts().first().ok_or("a part")?.opened))
}

fn passed(text: &str) -> Result<Passed, Box<dyn std::error::Error>> {
    let rig = Rig::new();
    let opened = opened(&rig, text)?;
    let forgetful = Cache::new(0);
    let io = Io { cache: &forgetful, ..rig.io() };
    let spans = opened.rows.spans(rig.io(), 0..opened.rows.count())?;
    let file = Container::open(rig.io(), &text_path(opened.id))?;
    let (frames, blocks) = (file.length("frame-index") / 28, file.length("frames").div_ceil(BLOCK));
    let faults = &rig.files.faults;
    let (before, looked, mut whole) = (bytes_read(faults), faults.reads(), true);
    for unit in spans.chunks(UNIT) {
        whole &= opened.passages(io, unit)?.iter().all(|passage| text.contains(passage.as_str()));
    }
    let read = bytes_read(faults).saturating_sub(before) / BLOCK;
    Ok(Passed { frames, blocks, read, looks: faults.reads().saturating_sub(looked), whole })
}

fn letters(seeded: &mut Seeded, count: usize) -> String {
    seeded.bytes(count).into_iter().map(|byte| char::from(b' '.saturating_add(byte % 95))).collect()
}

#[test]
fn a_pass_over_the_passages_of_a_long_document_decodes_each_frame_once() -> Tested {
    let mut seeded = Seeded::new(61);
    let lines: Vec<String> = (0..LINES).map(|_| letters(&mut seeded, LINE)).collect();
    let passed = passed(&lines.join("\n"))?;
    assert_eq!((passed.frames, passed.blocks, passed.read, passed.whole), (9, 8, 15, true));
    Ok(())
}

#[test]
fn a_pass_over_the_passages_of_one_line_beyond_the_kept_bytes_decodes_its_frame_once() -> Tested {
    let mut seeded = Seeded::new(62);
    let passed = passed(&letters(&mut seeded, LINES * LINE))?;
    assert_eq!((passed.frames, passed.blocks, passed.read, passed.looks, passed.whole), (1, 8, 7, 13, true));
    Ok(())
}

use sift_core::hash::ContentHash;
use sift_core::markup::{markdown, plain};
use sift_core::passages::Policy;
use sift_index::collection::Collection;
use sift_index::segment::{Derived, built};
use sift_store::cache::Cache;
use sift_store::container::{BLOCK, Container, FINE};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_testkit::kit::drafted;
use sift_testkit::memory::bytes_read;

use crate::columns::field;
use crate::rig::{Rig, Tested, lex_path, text_path};

const NOTES: u32 = 5_000;
const ONE: u32 = 2_500;
const FRAMES: usize = 200;
const FRAME_EACH: usize = 33 << 10;

fn note(number: u32) -> Derived {
    let text = format!("# Note {number}\n\nThe ferry{number} leaves at noon.\n");
    let fields = [field("berth", &number.to_string())];
    drafted(ContentHash::of(text.as_bytes()), markdown(&text), &fields, Policy::STANDARD)
}

fn notes(collection: &Collection) -> Result<u64, Failure> {
    Ok(built(collection, collection.fresh(), (0..NOTES).map(note).collect())?.id)
}

fn cold<T>(rig: &Rig, look: impl FnOnce(Io<'_>) -> Result<T, Failure>) -> Result<u64, Failure> {
    let cache = Cache::new(8 << 20);
    let before = bytes_read(&rig.files.faults);
    look(Io { cache: &cache, ..rig.io() })?;
    Ok(bytes_read(&rig.files.faults).saturating_sub(before))
}

#[test]
fn one_entry_of_a_large_segment_costs_the_blocks_of_4_kibibytes_it_lies_in() -> Tested {
    let rig = Rig::new();
    let id = notes(&rig.collection()?)?;
    let texts = rig.texts(id)?;
    let (rows, words) = rig.opened(&lex_path(id).to_string_lossy())?;
    let content = texts.content(rig.io(), ONE)?.ok_or("a content")?;
    let word = ONE.to_string();
    assert_eq!(rows.entry(rig.io(), ONE)?.map(|entry| entry.span.content), Some(ONE));
    assert_eq!((texts.marks(rig.io(), &content)?.len(), texts.fields(rig.io(), &content)?.len()), (2, 1));
    assert_eq!(words.held(rig.io(), &word)?, 1);
    let read = [
        cold(&rig, |io| texts.content(io, ONE))?,
        cold(&rig, |io| texts.marks(io, &content))?,
        cold(&rig, |io| texts.fields(io, &content))?,
        cold(&rig, |io| rows.entry(io, ONE))?,
        cold(&rig, |io| words.held(io, &word))?,
        cold(&rig, |io| words.list(io, &word))?,
    ];
    assert_eq!(read, [FINE, FINE, FINE, FINE, 2 * FINE, 3 * FINE + BLOCK]);
    Ok(())
}

#[test]
fn one_line_of_a_long_text_costs_one_small_block_of_the_index_of_its_frames() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let lines = vec!["x".repeat(FRAME_EACH); FRAMES];
    let text = lines.join("\n");
    let draft = Derived { converted: plain(&text), cuts: Vec::new(), ..note(ONE) };
    let id = built(&collection, collection.fresh(), vec![draft])?.id;
    let (texts, file) = (rig.texts(id)?, Container::open(rig.io(), &text_path(id))?);
    let read = cold(&rig, |io| texts.lines(io, 0, 100, 100))?;
    assert_eq!(file.length("frame-index"), 5_600);
    assert_eq!(read, file.length("contents") + FINE + file.length("frames"));
    Ok(())
}

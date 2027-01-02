use std::fs;
use std::path::Path;

use sift_infer::outlines::PageOutliner;
use sift_infer::patches::{PatchBatch, PatchGrid, Patched, Raster};
use sift_infer::rounding::Shapes;
use sift_infer::session::Breakdown;
use sift_infer::session::decoding::{Decoding, DecodingSizes, TokensFed};
use sift_infer::session::lining::{LineNetworks, Lining, PictureFed};
use sift_infer::session::opening::ReaderRoute;
use sift_infer::session::reseating::{SeatsFilled, begin, reseat};
use sift_infer::session::viewing::Viewing;
use sift_infer::work::page_desk::PageDesk;
use sift_model::package::Device;
use sift_proto::page::Picture;
use sift_testkit::runtime::shared;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};
use sift_testkit::tiny_lines::TINY_CLASSES;
use sift_testkit::tiny_reader::{READER_HIDDEN, READER_LAYERS, SIGHT_MERGE, SIGHT_PATCH, SIGHT_SIDE};

use crate::Tested;
use crate::layout_package::layout_bench;
use crate::line_package::lines_bench;
use crate::reading_decoder::{bench, processor_files};

const SHEET: usize = 64;
const STRIP: usize = 64;
const STRIP_WIDE: usize = 12;
const GARBLED: u8 = 0xff;
const LENGTH_BYTES: usize = 8;

fn told<T>(answer: Result<T, Breakdown>) -> Option<String> {
    answer.err().map(|breakdown| breakdown.to_string())
}

const NO_NUMBER: &str = "the graph answered a value that is not a number";

#[test]
fn a_layout_network_that_answers_what_is_no_number_has_failed() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let mut outliner = PageOutliner::of(shared()?, &bench.package, Device::Cpu)?;
    let mut pixels = vec![9.0; PLAN_SIDE * PLAN_SIDE * 3];
    assert_eq!(told(outliner.outline(&pixels)), None);
    pixels.fill(f32::NAN);
    assert_eq!(told(outliner.outline(&pixels)).as_deref(), Some(NO_NUMBER));
    Ok(())
}

#[test]
fn a_line_model_that_answers_what_is_no_number_has_failed() -> Tested {
    let bench = lines_bench()?;
    let mut lining = Lining::open(shared()?, &bench.package.pieces(), ReaderRoute::Processor)?;
    for (tone, wanted) in [(1.0, None), (f32::NAN, Some(NO_NUMBER))] {
        let sheet = vec![tone; SHEET * SHEET];
        assert_eq!(
            told(lining.spots(&PictureFed { height: SHEET, width: SHEET, ink: &sheet })).as_deref(),
            wanted,
            "{tone}"
        );
        let strip = vec![tone; STRIP * STRIP_WIDE];
        let fed = PictureFed { height: STRIP, width: STRIP_WIDE, ink: &strip };
        let frames = lining.frames(&fed, &[i64::try_from(STRIP_WIDE)?], TINY_CLASSES);
        assert_eq!(told(frames).as_deref(), wanted, "{tone}");
    }
    Ok(())
}

#[test]
fn a_reading_model_whose_sight_or_words_are_no_numbers_has_failed() -> Tested {
    let bench = bench()?;
    let grid = PatchGrid { patch: SIGHT_PATCH, merge: SIGHT_MERGE, side: SIGHT_SIDE };
    let side = SIGHT_PATCH * SIGHT_MERGE;
    let pixels = vec![7_u8; side * side * 3];
    let cut = Patched::cut(&Raster { height: side, width: side, pixels: &pixels }, grid).ok_or("not cut")?;
    let mut viewing = Viewing::open(shared()?, &bench.single.sight, ReaderRoute::Processor)?;
    let mut batch = PatchBatch::of(&[cut], grid, Shapes::Exact);
    assert_eq!(told(viewing.look(&batch)), None);
    batch.values.fill(f32::NAN);
    assert_eq!(told(viewing.look(&batch)).as_deref(), Some(NO_NUMBER));
    let sizes = DecodingSizes { layers: READER_LAYERS, room: 3, prompt_rows: 1, shapes: Shapes::Exact };
    let mut decoding = Decoding::open(shared()?, &processor_files(&bench.single), sizes)?;
    for (tone, wanted) in [(0.5, None), (f32::NAN, Some(NO_NUMBER))] {
        let features = vec![tone; READER_HIDDEN];
        let fed =
            TokensFed { tokens: 1, ids: &[0], features: &features, pictured: &[1], positions: &[0; 3], real: &[1] };
        begin(&mut decoding, 1)?;
        let prompted = reseat(&mut decoding, &SeatsFilled { seats: &[0], idle: &[], fed: &fed });
        assert_eq!(told(prompted).as_deref(), wanted, "{tone}");
    }
    Ok(())
}

fn garble(weights: &Path) -> Tested {
    let mut bytes = fs::read(weights)?;
    let (length, _) = bytes.split_first_chunk::<LENGTH_BYTES>().ok_or("no header")?;
    let header = usize::try_from(u64::from_le_bytes(*length))?.saturating_add(LENGTH_BYTES);
    bytes.get_mut(header..).ok_or("no weights")?.fill(GARBLED);
    Ok(fs::write(weights, bytes)?)
}

#[test]
fn a_page_whose_layout_is_no_number_is_told_as_failed_and_not_as_empty() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    garble(&bench.folder().join("graphs.cpu").join("weights.safetensors"))?;
    let outliner = PageOutliner::of(shared()?, &bench.package, Device::Cpu)?;
    let mut desk = PageDesk::new(outliner, bench.package.recipe().labels.clone());
    let pixels = vec![3; PLAN_SIDE * PLAN_SIDE * 3];
    let side = u32::try_from(PLAN_SIDE)?;
    let page = Picture::new(side, side, pixels)?;
    crate::page_run::laid(&mut desk, 1, &[page], None)?;
    assert_eq!(told(desk.turn(None)).as_deref(), Some(NO_NUMBER));
    Ok(())
}

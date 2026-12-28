use std::path::{Path, PathBuf};

use sift_infer::outlines::PageOutliner;
use sift_infer::patches::Raster;
use sift_infer::regions::RegionReader;
use sift_model::package::Device;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::layout_package::layout_bench;
use crate::reading_decoder::bench;

const READER_PARTS: [&str; 6] = ["sight", "prompt", "step", "fold", "stack", "seat"];
const PAGES: usize = 9;
const TALL: usize = 40;
const WIDE: usize = 30;
const PAGE_BYTES: usize = TALL * WIDE * 3;

pub(crate) fn rung_at(package: &Path, name: &str, record: &str, parts: &[&str]) -> Result<PathBuf, std::io::Error> {
    let rung = package.join("engines").join("a-gpu-1.0").join(name);
    for part in parts {
        std::fs::create_dir_all(rung.join(part))?;
        std::fs::write(rung.join(part).join("context.onnx"), b"no graph")?;
    }
    if !record.is_empty() {
        std::fs::write(rung.join("engine.json"), record)?;
    }
    Ok(rung)
}

pub(crate) const UNRECORDED: &str =
    "the record beside this engine cannot be used, as it is missing: build the engine again with `sift-model engine`";
pub(crate) const NO_ENGINES_HERE: &str =
    "the runtime failed: TensorRT execution provider is not enabled in this build.";

#[test]
fn a_layout_engine_is_taken_only_under_a_record_that_says_the_model_s_side() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let runtime = sift_testkit::runtime::shared()?;
    let folder = bench.folder();
    let said = |rung: &Path| {
        PageOutliner::on_engine(runtime, &bench.package, rung).map(|_| ()).map_err(|refused| refused.to_string())
    };
    let bare = rung_at(&folder, "8x16", "", &["layout"])?;
    assert_eq!(said(&bare), Err(UNRECORDED.to_owned()));
    let other = rung_at(&folder, "8x32", "{\"rows\":8,\"tokens\":32}", &["layout"])?;
    let sided = "the record beside this engine cannot be used, as it says pages of 32 pixels a side, where this \
                 model's have 64: build the engine again with `sift-model engine`";
    assert_eq!(said(&other), Err(sided.to_owned()));
    let right = rung_at(&folder, "8x64", "{\"rows\":8,\"tokens\":64}", &["layout"])?;
    assert_eq!(said(&right), Err(NO_ENGINES_HERE.to_owned()));
    Ok(())
}

#[test]
fn more_pages_than_the_layout_model_takes_at_once_come_back_as_they_do_one_by_one() -> Tested {
    let bench = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let mut outliner = PageOutliner::of(sift_testkit::runtime::shared()?, &bench.package, Device::Cpu)?;
    let mut seeded = Seeded::new(11);
    let pixels: Vec<u8> = (0..PAGES * PAGE_BYTES).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect();
    let pages: Vec<Raster<'_>> =
        pixels.chunks(PAGE_BYTES).map(|page| Raster { height: TALL, width: WIDE, pixels: page }).collect();
    let mut alone = Vec::new();
    for page in &pages {
        alone.extend(outliner.regions(std::slice::from_ref(page))?);
    }
    let together = outliner.regions(&pages)?;
    assert_eq!(together.len(), PAGES);
    assert_eq!(together, alone);
    assert!(together.iter().any(|found| !found.is_empty()), "no page holds a region");
    Ok(())
}

#[test]
fn a_reader_s_engines_are_taken_only_under_a_record_that_holds_its_prompts() -> Tested {
    let bench = bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let folder = bench.folder();
    let said = |rung: &Path| {
        RegionReader::on_engines(runtime, &bench.package, rung).map(|_| ()).map_err(|refused| refused.to_string())
    };
    let bare = rung_at(&folder, "8x16", "", &READER_PARTS)?;
    assert_eq!(said(&bare), Err(UNRECORDED.to_owned()));
    let short = rung_at(&folder, "8x8", "{\"rows\":8,\"tokens\":8}", &READER_PARTS)?;
    let cut = "the record beside this engine cannot be used, as it says prompts of 8 tokens, where one of this model \
               has up to 320: build the engine again with `sift-model engine`";
    assert_eq!(said(&short), Err(cut.to_owned()));
    let right = rung_at(&folder, "8x320", "{\"rows\":8,\"tokens\":320}", &READER_PARTS)?;
    assert_eq!(said(&right), Err(NO_ENGINES_HERE.to_owned()));
    Ok(())
}

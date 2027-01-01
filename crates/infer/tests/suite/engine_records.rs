use std::path::{Path, PathBuf};

use sift_infer::outlines::PageOutliner;
use sift_infer::regions::RegionReader;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::layout_package::layout_bench;
use crate::reading_decoder::bench;

const READER_PARTS: [&str; 6] = ["sight", "prompt", "step", "fold", "stack", "seat"];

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

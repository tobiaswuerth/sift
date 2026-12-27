use std::cell::RefCell;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_infer::journal::Journal;
use sift_infer::outlines::PageOutliner;
use sift_infer::patches::Raster;
use sift_infer::regions::RegionReader;
use sift_infer::session::Breakdown;
use sift_infer::session::rungs::{first_rung, noting};
use sift_infer::session::sparing::GpuRoom;
use sift_model::package::Device;
use sift_model::trial::EngineTrial;
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::binary::{hello, run};
use crate::layout_package::layout_bench;
use crate::network::Told;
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

#[test]
fn the_first_rung_that_opens_is_taken_and_every_rung_is_tried_once() -> Tested {
    let (home, runtime) = (tempfile::tempdir()?, sift_testkit::runtime::shared()?);
    let none = first_rung(runtime, home.path(), |_| Ok(0_u8)).map_err(|refused| refused.to_string());
    assert_eq!(
        none,
        Err(format!(
            "no engine lies under {}: `sift reader FOLDER` builds the engines of a reading folder, `sift-model engine` that of one package",
            home.path().join("engines").display()
        ))
    );
    let small = rung_at(home.path(), "2x64", "", &["sight", "step"])?;
    let large = rung_at(home.path(), "8x64", "", &["sight", "step"])?;
    for wanted in [&small, &large] {
        let open = |rung: &Path| if rung == wanted.as_path() { Ok(rung.to_owned()) } else { Err(Breakdown::Unranked) };
        assert_eq!(first_rung(runtime, home.path(), open).map_err(|refused| refused.to_string()), Ok(wanted.clone()));
    }
    let tried = RefCell::new(Vec::new());
    let all = first_rung(runtime, home.path(), |rung| {
        tried.borrow_mut().push(rung.to_owned());
        Err::<u8, Breakdown>(Breakdown::Unranked)
    });
    let mut tried = tried.into_inner();
    tried.sort();
    assert_eq!(tried, [small.clone(), large.clone()]);
    let Err(Breakdown::Engines { folder, refused }) = all else { return Err("every rung was refused".into()) };
    let mut named: Vec<PathBuf> = refused.into_iter().map(|refusal| refusal.path).collect();
    named.sort();
    assert_eq!((folder, named), (home.path().join("engines"), vec![small, large]));
    Ok(())
}

#[test]
fn a_rung_that_is_passed_over_for_another_is_told_with_its_reason_and_none_where_none_opens() -> Tested {
    let (home, told) = (tempfile::tempdir()?, Told::default());
    let runtime = noting(sift_testkit::runtime::shared()?, Journal::new(told.log(), Arc::new(Still::default())));
    rung_at(home.path(), "2x64", "", &["sight", "step"])?;
    rung_at(home.path(), "8x64", "", &["sight", "step"])?;
    let none = first_rung(&runtime, home.path(), |_| Err::<u8, Breakdown>(Breakdown::Number));
    assert!(matches!(none, Err(Breakdown::Engines { .. })));
    assert_eq!(told.text(), "");
    let refused = RefCell::new(None);
    let taken = first_rung(&runtime, home.path(), |rung| {
        let first = refused.borrow().is_none();
        if first {
            refused.replace(Some(rung.to_owned()));
        }
        if first { Err(Breakdown::Number) } else { Ok(rung.to_owned()) }
    });
    let passed = refused.into_inner().ok_or("no rung was tried")?;
    assert_ne!(taken.map_err(|fault| fault.to_string()), Ok(passed.clone()));
    let named = passed.strip_prefix(home.path().join("engines"))?.display().to_string();
    let reason = "the graph answered a value that is not a number";
    assert_eq!(told.text(), format!("sift-model: an engine was passed over: {named}: {reason}\n"));
    Ok(())
}

#[test]
fn the_set_of_engines_that_fits_by_its_trial_comes_first_and_where_none_fits_the_smallest_need() -> Tested {
    let home = tempfile::tempdir()?;
    let made = |name: &str| rung_at(home.path(), name, "", &["sight", "step"]);
    let rungs = [made("1x64")?, made("4x64")?, made("8x64")?];
    let noted = |at: usize, mebibytes: u32| {
        let trial = EngineTrial { mebibytes, tokens_a_second: 1 };
        std::fs::write(rungs.get(at).ok_or("a rung")?.join("trial.json"), trial.written())
            .map_err(Box::<dyn Error>::from)
    };
    let beside = |free: Option<u64>, spared: u64| -> Result<Vec<String>, Box<dyn Error>> {
        let room = GpuRoom { free: Arc::new(move || free), spared };
        let runtime = sift_testkit::runtime::shared()?.roomed(room);
        let tried = RefCell::new(Vec::new());
        let refused = first_rung(&runtime, home.path(), |found| {
            tried.borrow_mut().extend(found.file_name().map(|name| name.to_string_lossy().into_owned()));
            Err::<u8, Breakdown>(Breakdown::Unranked)
        });
        let Err(Breakdown::Engines { .. }) = refused else { return Err("every set was refused".into()) };
        Ok(tried.into_inner())
    };
    let order = |free: Option<u64>| beside(free, 0);
    noted(0, 9_000)?;
    noted(1, 10_000)?;
    noted(2, 12_000)?;
    let all = order(None)?;
    assert_eq!(all, order(Some(13_024 << 20))?);
    let tight = order(Some(13_023 << 20))?;
    assert_eq!(tight.last().map(String::as_str), Some("8x64"));
    assert_eq!(order(Some(10_024 << 20))?, ["1x64", "4x64", "8x64"]);
    assert_eq!(order(Some(1 << 20))?, ["1x64", "4x64", "8x64"]);
    assert_eq!(beside(Some(14_024 << 20), 1_000 << 20)?, all);
    assert_eq!(beside(Some(14_024 << 20), 1_001 << 20)?, tight);
    assert_eq!(beside(Some(14_024 << 20), u64::MAX)?, ["1x64", "4x64", "8x64"]);
    std::fs::write(rungs.first().ok_or("a rung")?.join("trial.json"), "{}")?;
    assert_eq!(order(Some(1 << 20))?, ["4x64", "8x64"]);
    std::fs::remove_file(rungs.last().ok_or("a rung")?.join("trial.json"))?;
    assert_eq!(order(Some(1 << 20))?, ["8x64", "4x64"]);
    Ok(())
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

#[test]
fn a_reading_worker_on_the_engine_route_says_where_no_engine_lies_and_takes_no_other_gpu_route() -> Tested {
    let (reading, layout) = (bench()?, layout_bench(PLAN_SIDE, CellScores::Varied)?);
    let (reader, laid) = (reading.folder(), layout.folder());
    let given = laid.to_string_lossy();
    let none = run(&reader, &["--layout", &given, "--device", "tensorrt"], &[hello("")])?;
    let nowhere = format!(
        "sift-model: no engine lies under {}: `sift reader FOLDER` builds the engines of a reading folder, `sift-model engine` that of one package\n",
        laid.join("engines").display()
    );
    assert_eq!((none.code, none.errors), (Some(1), nowhere));
    rung_at(&laid, "8x64", "{\"rows\":8,\"tokens\":64}", &["layout"])?;
    let refused = run(&reader, &["--layout", &given, "--device", "tensorrt"], &[hello("")])?;
    let every = format!("sift-model: every engine context under {} was refused: ", laid.join("engines").display());
    assert_eq!(refused.code, Some(1));
    assert!(refused.errors.starts_with(&every) && refused.errors.contains(NO_ENGINES_HERE), "{}", refused.errors);
    let other = run(&reader, &["--layout", &given, "--device", "rtx"], &[hello("")])?;
    let neither = "sift-model: a reading model runs on TensorRT or on the processor: give one of them as --device\n";
    assert_eq!((other.code, other.errors.as_str()), (Some(1), neither));
    Ok(())
}

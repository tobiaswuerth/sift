use std::io;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_infer::line_reader::LinesReader;
use sift_infer::outlines::PageOutliner;
use sift_infer::pack::engine;
use sift_infer::package_trial::{PackageTrial, lines_run, outline_run};
use sift_model::package::Device;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};

use crate::Tested;
use crate::engine::compile;
use crate::layout_package::layout_bench;
use crate::line_package::lines_bench;
use crate::reading_rungs::{NO_ENGINES_HERE, UNRECORDED};
use crate::session::runtime;

#[test]
fn a_trial_of_the_layout_network_counts_its_pages_and_one_of_the_line_model_its_lines() -> Tested {
    let layout = layout_bench(PLAN_SIDE, CellScores::Varied)?;
    let mut outlined = outline_run(PageOutliner::of(runtime()?, &layout.package, Device::Cpu)?, 48, 3);
    assert_eq!([outlined()?, outlined()?], [3, 3]);
    let lines = lines_bench()?;
    let mut reread = lines_run(LinesReader::of(runtime()?, &lines.package)?);
    let drawn = u64::try_from(lines.package.reference().lines.len())?;
    assert_eq!(([reread()?, reread()?], drawn > 0), ([drawn, drawn], true));
    Ok(())
}

#[test]
fn a_trial_opens_the_engines_of_a_layout_and_of_a_line_package_too() -> Tested {
    let (layout, lines) = (layout_bench(PLAN_SIDE, CellScores::Varied)?, lines_bench()?);
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    for package in [layout.folder(), lines.folder()] {
        let built = engine(&package, &builder)?.folder;
        let clock = Still::default();
        let files = Disk::from(std::sync::Arc::new(Still::default()));
        let free = || Ok(8 << 30);
        let trial = PackageTrial {
            runtime: runtime()?,
            files: &files,
            clock: &clock,
            free: &free,
            package: &package,
            engine: &built,
            opening: Deadline::within(&clock, Duration::from_secs(60)),
        };
        let refused = trial.note(&mut io::sink()).map_err(|fault| fault.to_string());
        assert_eq!(refused, Err(NO_ENGINES_HERE.to_owned()));
        assert!(!built.join("trial.json").exists());
        std::fs::remove_file(built.join("engine.json"))?;
        let unsized_now = trial.note(&mut io::sink()).map_err(|fault| fault.to_string());
        assert_eq!(unsized_now, Err(UNRECORDED.to_owned()));
    }
    Ok(())
}

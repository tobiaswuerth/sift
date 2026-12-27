use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_encode::worker::Program;
use sift_encode::{PageReader, WorkerFault, WorkerPatience};
use sift_engine::account::{GpuAccount, GpuShare, GpuSharer};
use sift_engine::call::Wait;
use sift_engine::config::{Config, ModelChoice, Secret, WorkerAt};
use sift_model::libraries::ModelRoute;
use sift_model::reading_folder::ReadingFolder;
use sift_model::trial::EngineTrial;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::scan::started;

use crate::rig::Tested;
use crate::scans::{Scans, only};

const MEBIBYTE: u64 = 1 << 20;

fn package_at(folder: &Path, kind: &str, mebibytes: u32) -> Result<PathBuf, std::io::Error> {
    let engine = folder.join("engines").join("a-gpu-1.0").join("32x4096");
    fs::create_dir_all(&engine)?;
    fs::write(folder.join("package.json"), format!("{{\"kind\":\"{kind}\"}}"))?;
    fs::write(engine.join("engine.json"), "{\"rows\":32,\"tokens\":4096}")?;
    fs::write(engine.join("trial.json"), EngineTrial { mebibytes, tokens_a_second: 1 }.written())?;
    Ok(folder.to_owned())
}

#[test]
fn a_model_leaves_free_what_the_others_take_that_are_set_and_not_loaded() -> Tested {
    let home = tempfile::tempdir()?;
    let (encoder, ranker) = (home.path().join("encoder"), home.path().join("ranker"));
    let reader = home.path().join("reader");
    package_at(&encoder, "embedding", 5_000)?;
    package_at(&ranker, "ranking", 1_300)?;
    package_at(&reader.join("one"), "reading", 2_000)?;
    package_at(&reader.join("two"), "describing", 3_000)?;
    fs::write(reader.join("a-note.txt"), "of a person")?;
    let layout = reader.join("three").join("engines").join("a-gpu-1.0").join("1x640");
    fs::create_dir_all(&layout)?;
    fs::write(reader.join("three").join("package.json"), "{\"kind\":\"layout\"}")?;
    fs::write(layout.join("context.onnx"), "a graph")?;
    fs::write(layout.join("engine.plan"), vec![0; 7 << 20])?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let (files, deadline) = (Disk::from(Arc::clone(&clock)), Deadline::within(clock.as_ref(), Duration::from_secs(60)));
    let account = GpuAccount::default();
    let spared = || {
        [GpuShare::Embedding, GpuShare::Ranking, GpuShare::Reading]
            .map(|asking| account.spared(&files, asking, deadline) / MEBIBYTE)
    };
    let set = |share: GpuShare, folder: &Path, held: bool| {
        account.settle(share, Some(GpuSharer { folder: folder.to_owned(), loaded: Box::new(move || held) }));
    };
    assert_eq!(spared(), [0, 0, 0]);
    set(GpuShare::Embedding, &encoder, false);
    assert_eq!(spared(), [0, 5_000, 5_000]);
    set(GpuShare::Ranking, &ranker, false);
    set(GpuShare::Reading, &reader, false);
    assert_eq!(spared(), [6_307, 10_007, 6_300]);
    set(GpuShare::Embedding, &encoder, true);
    assert_eq!(spared(), [6_307, 5_007, 1_300]);
    account.settle(GpuShare::Reading, None);
    assert_eq!(spared(), [1_300, 0, 1_300]);
    fs::write(ranker.join("package.json"), "no package")?;
    set(GpuShare::Reading, &home.path().join("gone"), false);
    assert_eq!(spared(), [0, 0, 0]);
    Ok(())
}

fn told(set: impl FnOnce(&mut Config)) -> Result<Vec<u64>, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let ranker = package_at(&scans.rig.dir.path().join("a-ranker"), "ranking", 1_300)?;
    let encoder = package_at(&scans.rig.dir.path().join("an-encoder"), "embedding", 5_000)?;
    scans.rig.configure(|config| {
        config.route = Some(ModelRoute::TensorRt);
        config.ranker = ModelChoice::Package(ranker);
        config.model = ModelChoice::Package(encoder);
        set(config);
    })?;
    let spares = Arc::new(Mutex::new(Vec::new()));
    let (heard, launch) = (Arc::clone(&spares), started(Arc::clone(&scans.fake), Arc::clone(&scans.started)));
    let mut chosen = scans.options()?;
    let start = move |program: &Program,
                      model: &ReadingFolder,
                      patience: &WorkerPatience|
          -> Result<Arc<dyn PageReader>, WorkerFault> {
        locked(&heard).push(program.spare / MEBIBYTE);
        launch(program, model, patience)
    };
    chosen.launcher = Arc::new(start);
    let synced = only(&scans.engine_with(chosen)?, "scans", Wait::Pages)?;
    assert_eq!(synced.pages.pages, 0);
    let told = locked(&spares).clone();
    Ok(told)
}

#[test]
fn a_worker_is_told_at_its_start_what_to_leave_free_where_the_models_run_on_tensorrt() -> Tested {
    assert_eq!(told(|_config| {})?, [6_300]);
    Ok(())
}

#[test]
fn a_worker_is_told_to_leave_free_nothing_for_a_model_that_is_not_set() -> Tested {
    assert_eq!(told(|config| config.model = ModelChoice::Without)?, [1_300]);
    assert_eq!(told(|config| config.ranker = ModelChoice::Without)?, [5_000]);
    Ok(())
}

#[test]
fn a_worker_is_told_to_leave_free_nothing_for_a_ranker_that_runs_on_another_machine() -> Tested {
    let elsewhere = WorkerAt { address: "192.0.2.1:7000".to_owned(), token: Secret::new("a-token") };
    assert_eq!(told(|config| config.ranker_worker = Some(elsewhere))?, [5_000]);
    Ok(())
}

#[test]
fn a_worker_is_told_to_leave_nothing_free_where_the_models_run_on_the_processor() -> Tested {
    assert_eq!(told(|config| config.route = Some(ModelRoute::Cpu))?, [0]);
    Ok(())
}

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use sift_core::time::Clock;
use sift_engine::config::{Config, ModelChoice};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_testkit::reading_models::{describer_stub, lay_stubs, layout_stub, lines_stub, pack_both, reader_stub};
use sift_testkit::scan::scanned;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::rig::{Sandbox, Tested, at, configure_runtime, json, refused, sandbox, set_package, sift, text, worker};
use crate::scene::{Scene, at_step, defaults};

const LIES_ASIDE: &str = "name one folder in which its packages lie side by side, one of the kind reading and one of \
                          the kind layout, each as `sift-model pack` wrote it";

fn files() -> Disk {
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    Disk::from(clock)
}

fn stub(kit: &Sandbox) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let folder = kit.root.join("reader");
    lay_stubs(&files(), &folder, "one")?;
    Ok(folder)
}

fn add_a_scan(kit: &Sandbox) -> Tested {
    let folder = kit.root.join("scans");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("a.bmp"), scanned("a.bmp")?)?;
    json(&sift(&kit.home, &["add", "scans", &text(&folder)])?)?;
    Ok(())
}

fn told(home: &Path) -> Result<Value, Box<dyn std::error::Error>> {
    Ok(at(&json(&sift(home, &["status"])?)?, "/reader"))
}

#[test]
fn a_reading_model_is_set_by_the_folder_of_its_packages_and_cleared_again() -> Tested {
    let kit = sandbox()?;
    let folder = text(&stub(&kit)?);
    let set = json(&sift(&kit.home, &["reader", &folder])?)?;
    assert_eq!(set, json!({ "reader": folder }));
    assert_eq!(told(&kit.home)?, json!("not loaded"));
    let settings = fs::read_to_string(kit.home.join("sift.toml"))?;
    assert!(settings.contains("[reader]"), "{settings}");
    set_package(&kit.home, "reader", "none")?;
    assert_eq!(told(&kit.home)?, json!("none"));
    Ok(())
}

#[test]
fn a_folder_that_holds_no_whole_reading_model_is_refused_with_what_it_lacks_and_changes_nothing() -> Tested {
    let kit = sandbox()?;
    let folder = text(&stub(&kit)?);
    json(&sift(&kit.home, &["reader", &folder])?)?;
    let blind = kit.root.join("blind");
    let lone = reader_stub(&files(), &blind, "one")?;
    let mute = kit.root.join("mute");
    layout_stub(&files(), &mute, "one")?;
    let cases = [
        (&blind, "lacks a layout package"),
        (&mute, "lacks a reading package"),
        (&kit.root.join("absent"), "is gone or holds nothing (a drive that is not connected can leave it so)"),
        (&lone, "is one package itself"),
    ];
    for (given, what) in cases {
        let (code, said) = refused(&sift(&kit.home, &["reader", &text(given)])?);
        assert_eq!(code, Some(1));
        let wanted = format!("sift: `{}` holds no whole reading model, as it {what}: {LIES_ASIDE}", given.display());
        assert_eq!(said, wanted);
    }
    let altered = kit.root.join("altered");
    let layout = layout_stub(&files(), &altered, "one")?;
    reader_stub(&files(), &altered, "one")?;
    fs::write(layout.join("cpu").join("layout.onnx"), "changed")?;
    let (_, changed) = refused(&sift(&kit.home, &["reader", &text(&altered)])?);
    assert!(changed.contains("it was changed or damaged after it was built"), "{changed}");
    assert_eq!(told(&kit.home)?, json!("not loaded"));
    Ok(())
}

#[test]
fn a_model_that_reads_no_pages_and_a_part_of_one_that_does_are_sent_to_the_command_that_takes_them() -> Tested {
    let kit = sandbox()?;
    let models = kit.root.join("models");
    let cases = [
        (
            TinyModel::Qwen3,
            "this model encodes and reads no pages: write its folder as `package` under `[model]` in sift.toml",
        ),
        (
            TinyModel::Ranker,
            "this model ranks and reads no pages: write its folder as `package` under `[ranker]` in sift.toml",
        ),
    ];
    for (model, said) in cases {
        let folder = text(&packaged(&models, model)?);
        let expected = (Some(1), format!("sift: {said}"));
        assert_eq!(refused(&sift(&kit.home, &["reader", &folder])?), expected);
    }
    Ok(())
}

#[test]
fn a_reading_model_named_where_another_belongs_is_sent_by_setup_to_the_command_that_takes_it() -> Tested {
    let scene = Scene::begin()?;
    let shelf = scene.place("reader");
    let stubs = [reader_stub, layout_stub, lines_stub, describer_stub];
    let parts = stubs.iter().map(|stub| stub(&files(), &shelf, "one")).collect::<Result<Vec<PathBuf>, _>>()?;
    let said = "this package is one part of a reading model and neither encodes nor ranks: set the folder in \
                which all its parts lie with `sift reader FOLDER`";
    let whole = "this folder holds a reading model, which neither encodes nor ranks: set it with `sift reader \
                 FOLDER`";
    for (given, advice) in parts.iter().map(|part| (part, said)).chain([(&shelf, whole)]) {
        let package = ModelChoice::Package(given.clone());
        for (step, config) in [
            ("model", Config { model: package.clone(), ranker: ModelChoice::Without, ..Config::default() }),
            ("ranker", Config { ranker: package, model: ModelChoice::Without, ..Config::default() }),
        ] {
            scene.counter.home.write(&config)?;
            let told = at_step(&scene.run(&defaults(), None).told, step)?;
            let anew =
                format!("write another folder as `package` under `[{step}]` in sift.toml, or take that line out");
            assert_eq!((at(&told, "/state"), at(&told, "/why")), (json!("failed"), json!(format!("{advice}: {anew}"))));
        }
    }
    Ok(())
}

#[test]
fn a_real_worker_reads_the_scans_of_a_folder_with_the_reading_model_that_is_set() -> Tested {
    worker()?;
    let kit = sandbox()?;
    configure_runtime(&kit.home)?;
    add_a_scan(&kit)?;
    let folder = kit.root.join("reader");
    pack_both(&folder)?;
    json(&sift(&kit.home, &["reader", &text(&folder)])?)?;
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    assert_eq!((at(&synced, "/synced/0/pages/entered/read"), at(&synced, "/synced/0/fault")), (json!(1), Value::Null));
    Ok(())
}

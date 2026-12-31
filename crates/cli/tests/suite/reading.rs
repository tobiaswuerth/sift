use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use sift_engine::config::{Config, ModelChoice};
use sift_engine::reply::ModelStatus;
use sift_testkit::reading_models::{describer_stub, lay_stubs, layout_stub, lines_stub, pack_both, reader_stub};
use sift_testkit::scan::scanned;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::hanging::files;
use crate::rig::{Sandbox, Tested, at, configure_runtime, json, sandbox, set_package, sift, text, worker};
use crate::scene::{Scene, at_step, defaults, kept, last, verifying};

const LIES_ASIDE: &str = "name one folder in which its packages lie side by side, one of the kind reading and one of \
                          the kind layout, each as `sift-model pack` wrote it";
const ANOTHER: &str = "write another folder as `package` under `[reader]` in sift.toml, or take that line out";

fn add_a_scan(kit: &Sandbox) -> Tested {
    let folder = kit.root.join("scans");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("a.bmp"), scanned("a.bmp")?)?;
    json(&sift(&kit.home, &["add", "scans", &text(&folder)])?)?;
    Ok(())
}

fn naming(folder: PathBuf) -> Config {
    Config { reader: ModelChoice::Package(folder), model: ModelChoice::Without, ..kept() }
}

fn refusal(scene: &Scene, folder: PathBuf) -> Result<String, Box<dyn std::error::Error>> {
    let (shown, set) = (text(&folder), naming(folder));
    scene.counter.home.write(&set)?;
    let seen = scene.run(&verifying(defaults()), Some("\n\n"));
    let told = at_step(&seen.told, "reader")?;
    assert_eq!((seen.ready, at(&told, "/state")), (Ok(false), json!("failed")), "{told}");
    assert_eq!(at(&last(&seen.told)?, "/missing").as_array().map(Vec::len), Some(1));
    assert_eq!((scene.counter.home.read()?, seen.loads.len()), (set, 0), "{shown}");
    let why = at(&told, "/why").as_str().ok_or("a reason")?.to_owned();
    assert!(seen.said.contains(&format!(" cannot be used: {why}\n")), "{}", seen.said);
    Ok(why.strip_suffix(&format!(": {ANOTHER}")).ok_or("the way out")?.to_owned())
}

#[test]
fn a_reading_folder_that_the_settings_name_is_used_and_none_is_used_no_more() -> Tested {
    let kit = sandbox()?;
    let folder = kit.root.join("reader");
    lay_stubs(&files(), &folder, "one")?;
    let told =
        || -> Result<Value, Box<dyn std::error::Error>> { Ok(at(&json(&sift(&kit.home, &["status"])?)?, "/reader")) };
    for (package, status) in [(text(&folder).as_str(), "not loaded"), ("none", "none")] {
        set_package(&kit.home, "reader", package)?;
        assert_eq!(told()?, json!(status), "{package}");
    }
    Ok(())
}

#[test]
fn a_folder_that_holds_no_whole_reading_model_is_told_by_setup_with_what_it_lacks_and_stays_as_it_is_set() -> Tested {
    let scene = Scene::begin()?;
    let [blind, mute, absent] = ["blind", "mute", "absent"].map(|name| scene.place(name));
    let lone = reader_stub(&files(), &blind, "one")?;
    layout_stub(&files(), &mute, "one")?;
    let cases = [
        (blind, "lacks a layout package"),
        (mute, "lacks a reading package"),
        (absent, "is gone or holds nothing (a drive that is not connected can leave it so)"),
        (lone, "is one package itself"),
    ];
    for (given, what) in cases {
        let shown = text(&given).replace(&text(scene.folder.path()), "PLACE");
        let wanted = format!("`{shown}` holds no whole reading model, as it {what}: {LIES_ASIDE}");
        assert_eq!(refusal(&scene, given)?, wanted);
    }
    let altered = scene.place("altered");
    let layout = layout_stub(&files(), &altered, "one")?;
    reader_stub(&files(), &altered, "one")?;
    fs::write(layout.join("cpu").join("layout.onnx"), "changed")?;
    let changed = refusal(&scene, altered)?;
    assert!(changed.contains("it was changed or damaged after it was built"), "{changed}");
    Ok(())
}

#[test]
fn a_model_that_reads_no_pages_is_sent_from_the_place_of_the_reader_to_the_one_where_it_belongs() -> Tested {
    let scene = Scene::begin()?;
    let cases = [
        (
            TinyModel::Qwen3Mha,
            "this model encodes and reads no pages: write its folder as `package` under `[model]` in sift.toml",
        ),
        (
            TinyModel::Ranker,
            "this model ranks and reads no pages: write its folder as `package` under `[ranker]` in sift.toml",
        ),
    ];
    for (model, said) in cases {
        assert_eq!(refusal(&scene, packaged(&scene.place("models"), model)?)?, said);
    }
    Ok(())
}

#[test]
fn a_reading_model_named_where_another_belongs_is_sent_by_setup_to_the_place_where_it_belongs() -> Tested {
    let scene = Scene::begin()?;
    let shelf = scene.place("reader");
    let stubs = [reader_stub, layout_stub, lines_stub, describer_stub];
    let parts = stubs.iter().map(|stub| stub(&files(), &shelf, "one")).collect::<Result<Vec<PathBuf>, _>>()?;
    let said = "this package is one part of a reading model and neither encodes nor ranks: write the folder in which \
                all its parts lie as `package` under `[reader]` in sift.toml";
    let whole = "this folder holds a reading model, which neither encodes nor ranks: write it as `package` under \
                 `[reader]` in sift.toml";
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
fn a_reading_model_that_cannot_run_is_told_with_the_reason_and_setup_is_not_called_ready() -> Tested {
    let broken = || ModelStatus::Failed("the package file `cpu/fold.onnx` cannot be loaded".to_owned());
    let scene = Scene { reader: broken, ..Scene::begin()? };
    let folder = scene.place("reader");
    lay_stubs(&files(), &folder, "one")?;
    scene.counter.home.write(&naming(folder))?;
    let seen = scene.run(&defaults(), None);
    let start = at_step(&seen.told, "start")?;
    let why = json!("the package file `cpu/fold.onnx` cannot be loaded");
    assert_eq!((at(&start, "/state"), at(&start, "/why")), (json!("failed"), why));
    let missing = at(&last(&seen.told)?, "/missing");
    assert_eq!((seen.ready, missing.as_array().map(Vec::len)), (Ok(false), Some(1)));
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
    set_package(&kit.home, "reader", &text(&folder))?;
    let synced = json(&sift(&kit.home, &["sync"])?)?;
    assert_eq!((at(&synced, "/synced/0/pages/entered/read"), at(&synced, "/synced/0/fault")), (json!(1), Value::Null));
    Ok(())
}

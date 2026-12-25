use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use sift_core::time::Clock;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_testkit::reading_models::{describer_stub, lay_stubs, layout_stub, lines_stub, pack_both, reader_stub};
use sift_testkit::scan::scanned;
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::vouched::papers_in;

use crate::rig::{Sandbox, Tested, at, configure_runtime, hinted, json, refused, sandbox, sift, text, worker};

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

fn scans(kit: &Sandbox) -> Tested {
    let folder = kit.root.join("scans");
    fs::create_dir_all(&folder)?;
    for file in ["a.bmp", "b.bmp"] {
        fs::write(folder.join(file), scanned(file)?)?;
    }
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
    assert_eq!(set, json!({ "reader": folder, "worker": null }));
    assert_eq!(told(&kit.home)?, json!("not loaded"));
    let settings = fs::read_to_string(kit.home.join("sift.toml"))?;
    assert!(settings.contains("[reader]"), "{settings}");
    let cleared = json(&sift(&kit.home, &["reader", "--none"])?)?;
    assert_eq!(cleared, json!({ "reader": null, "worker": null }));
    let settled = fs::read_to_string(kit.home.join("sift.toml"))?;
    assert!(settled.contains("[reader]\npackage = \"none\""), "{settled}");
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
    assert_eq!(at(&json(&sift(&kit.home, &["config"])?)?, "/file"), json!(text(&kit.home.join("sift.toml"))));
    Ok(())
}

#[test]
fn a_model_that_reads_no_pages_and_a_part_of_one_that_does_are_sent_to_the_command_that_takes_them() -> Tested {
    let kit = sandbox()?;
    let models = kit.root.join("models");
    let cases = [
        (TinyModel::Qwen3, "this model encodes and reads no pages: set it with `sift model FOLDER`"),
        (TinyModel::Ranker, "this model ranks and reads no pages: set it with `sift ranker FOLDER`"),
    ];
    for (model, said) in cases {
        let folder = text(&packaged(&models, model)?);
        let expected = (Some(1), hinted(&format!("sift: {said}"), &kit.home));
        assert_eq!(refused(&sift(&kit.home, &["reader", &folder])?), expected);
    }
    let shelf = kit.root.join("reader");
    let stubs = [reader_stub, layout_stub, lines_stub, describer_stub];
    let parts = stubs.iter().map(|stub| stub(&files(), &shelf, "one")).collect::<Result<Vec<PathBuf>, _>>()?;
    let said = "sift: this package is one part of a reading model and neither encodes nor ranks: set the folder in \
                which all its parts lie with `sift reader FOLDER`";
    let whole = "sift: this folder holds a reading model, which neither encodes nor ranks: set it with `sift reader \
                 FOLDER`";
    for (given, advice) in parts.iter().map(|part| (part, said)).chain([(&shelf, whole)]) {
        for command in ["model", "ranker"] {
            let expected = (Some(1), hinted(advice, &kit.home));
            assert_eq!(refused(&sift(&kit.home, &[command, &text(given)])?), expected);
        }
    }
    Ok(())
}

#[test]
fn scans_wait_without_a_reading_model_and_are_read_behind_the_sync_once_one_is_set() -> Tested {
    worker()?;
    let kit = sandbox()?;
    configure_runtime(&kit.home)?;
    scans(&kit)?;
    json(&sift(&kit.home, &["reader", "--none"])?)?;
    let waiting = json(&sift(&kit.home, &["sync", "--wait", "pages"])?)?;
    let unread = json!({ "waiting": 2, "documents": 2, "state": "no reading model is set" });
    assert_eq!(at(&waiting, "/synced/0/pages"), unread);
    let folder = kit.root.join("reader");
    pack_both(&folder)?;
    json(&sift(&kit.home, &["reader", &text(&folder)])?)?;
    let synced = json(&sift(&kit.home, &["sync", "--wait", "pages"])?)?;
    assert_eq!((at(&synced, "/synced/0/pages"), at(&synced, "/synced/0/fault")), (Value::Null, Value::Null));
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(
        (at(&status, "/reader"), at(&status, "/reader_note")),
        (json!("ready on cpu (threads: 2)"), Value::Null)
    );
    let pages = at(&status, "/collections/0/pages");
    assert_eq!((at(&pages, "/waiting"), at(&pages, "/read"), at(&pages, "/refused")), (json!(0), json!(2), json!(0)));
    Ok(())
}

#[test]
fn a_reading_model_is_set_to_a_worker_on_another_machine_and_the_worker_leaves_with_it() -> Tested {
    let kit = sandbox()?;
    let folder = text(&stub(&kit)?);
    let certificate = text(&papers_in(&kit.root)?.certificate);
    let elsewhere = ["--worker", "tok@127.0.0.1:7000", "--certificate", &certificate];
    let set = json(&sift(&kit.home, &[&["reader", &folder], elsewhere.as_slice()].concat())?)?;
    assert_eq!(set, json!({ "reader": folder, "worker": "127.0.0.1:7000" }));
    let settings = fs::read_to_string(kit.home.join("sift.toml"))?;
    assert!(settings.contains("worker = \"tok@127.0.0.1:7000\"\nworker_certificate = "), "{settings}");
    for alone in [elsewhere.as_slice(), &["--none", "--worker", "tok@127.0.0.1:7000"]] {
        assert_eq!(refused(&sift(&kit.home, &[&["reader"], alone].concat())?).0, Some(2));
    }
    assert_eq!(json(&sift(&kit.home, &["reader", &folder])?)?, json!({ "reader": folder, "worker": null }));
    json(&sift(&kit.home, &[&["reader", &folder], elsewhere.as_slice()].concat())?)?;
    json(&sift(&kit.home, &["reader", "--none"])?)?;
    let settled = fs::read_to_string(kit.home.join("sift.toml"))?;
    assert!(!settled.contains("worker"), "{settled}");
    Ok(())
}

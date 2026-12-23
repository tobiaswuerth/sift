use std::fs;
use std::io;
use std::path::PathBuf;

use serde_json::json;
use sift_cli::arguments::{Caution, SetupArguments};
use sift_engine::config::{Config, ModelChoice, WorkerAt};
use sift_engine::fault::Fault;
use sift_fetch::transport::{Arrival, Served, Transport as _};
use sift_testkit::depot::Depot;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::named::OFFERED_NAME;
use crate::rig::{Tested, at, text};
use crate::scene::{Scene, accepted, at_step, first_flags, last, states, wished};

const WORKER: &str = "tok@models.example.org:7000";

fn verifying() -> SetupArguments {
    SetupArguments { caution: Caution { check: false, verify: true }, ..SetupArguments::default() }
}

#[test]
fn another_model_does_not_run_on_the_worker_that_serves_the_earlier_one() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&first_flags(&scene), None);
    let served = Config { worker: Some(WorkerAt::parse(WORKER)?), ..scene.whole() };
    scene.counter.home.write(&served)?;
    assert_eq!(scene.run(&wished(OFFERED_NAME), None).ready, Ok(true));
    assert_eq!(scene.counter.home.read()?, served);
    let other = packaged(&scene.folder.path().join("own"), TinyModel::Qwen3Mha)?;
    assert_eq!(scene.run(&wished(&text(&other)), None).ready, Ok(true));
    assert_eq!(scene.counter.home.read()?, Config { model: ModelChoice::Package(other), ..scene.kept() });
    Ok(())
}

#[test]
fn a_package_that_is_here_but_not_set_is_set_without_a_request() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&first_flags(&scene), None);
    assert_eq!(scene.run(&wished("none"), None).ready, Ok(true));
    let seen = scene.run(&wished(OFFERED_NAME), None);
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), scene.whole()));
    assert_eq!(at_step(&seen.told, "model")?, json!({"step": "model", "package": OFFERED_NAME, "state": "set"}));
    assert_eq!(scene.counter.dials.get(), 1);
    Ok(())
}

#[test]
fn folders_of_one_name_are_offered_names_of_their_own_and_a_taken_name_is_refused() -> Tested {
    let scene = Scene::begin()?;
    let (more, long) = (scene.folder.path().join("more"), scene.folder.path().join("n".repeat(70)));
    fs::create_dir_all(more.join("Harbor Notes"))?;
    fs::create_dir(&long)?;
    let (second, third) = (text(&more.join("Harbor Notes")), text(&long));
    let answers = format!("NOTES\n\n{second}\nharbor-notes\n\n{third}\n\nNOTES\n\n\n\nnone\nnone\n");
    let seen = scene.run(&SetupArguments::default(), Some(&answers));
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    assert!(seen.said.contains("`harbor-notes` is the name of NOTES: pick another name"), "{}", seen.said);
    let held: Vec<String> = scene.counter.home.read()?.collections.into_keys().collect();
    assert_eq!(held, ["harbor-notes".to_owned(), "harbor-notes-2".to_owned(), "n".repeat(60)]);
    Ok(())
}

#[test]
fn a_check_names_no_call_that_finishes_since_nothing_was_done() -> Tested {
    let scene = Scene::begin()?;
    let checking = Caution { check: true, verify: false };
    let seen = scene.run(&SetupArguments { caution: checking, ..first_flags(&scene) }, None);
    let wanted = json!({"step": "ready", "ready": false, "missing": [OFFERED_NAME], "next": null});
    assert_eq!((seen.ready, last(&seen.told)?), (Ok(false), wanted));
    Ok(())
}

#[test]
fn a_model_folder_that_is_gone_is_told_and_the_rest_is_set_up() -> Tested {
    let scene = Scene::begin()?;
    let folder = packaged(&scene.folder.path().join("own"), TinyModel::Qwen3Mha)?;
    let shown = text(&folder);
    scene.run(&SetupArguments { defaults: true, ..wished(&shown) }, None);
    fs::remove_dir_all(&folder)?;
    let notes = format!("harbor-notes={}", text(&scene.notes()));
    let seen = scene.run(&SetupArguments { collections: vec![notes], ..SetupArguments::default() }, Some(""));
    let wanted = [
        json!(["collection", "added"]),
        json!(["route", "kept"]),
        json!(["model", "failed"]),
        json!(["ranker", "kept"]),
        json!(["sync", "done"]),
        json!(["ready", null]),
    ];
    assert_eq!((seen.ready, states(&seen.told)?), (Ok(false), wanted.to_vec()));
    let model = at_step(&seen.told, "model")?;
    let advice = "give another with --model, or --model none";
    assert!(at(&model, "/why").as_str().is_some_and(|why| why.ends_with(advice)), "{model}");
    let told = "sift is not whole yet: a model it is set to use cannot be used, as its line above says\n";
    assert!(seen.said.ends_with(told), "{}", seen.said);
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": [shown], "next": null}));
    let heard =
        scene.run(&SetupArguments { model: None, ranker: None, ..SetupArguments::default() }, Some("\n\nnone\n\n"));
    let without = Config { model: ModelChoice::Without, ranker: ModelChoice::Without, ..scene.kept() };
    assert_eq!((heard.ready, scene.counter.home.read()?), (Ok(true), without), "{}", heard.said);
    Ok(())
}

#[test]
fn a_provided_package_that_is_gone_is_told_as_missing_and_only_one_that_is_asked_for_is_refused() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&first_flags(&scene), None);
    fs::remove_dir_all(scene.counter.resting_place())?;
    let seen = scene.run(&SetupArguments::default(), None);
    assert_eq!((seen.ready, at(&at_step(&seen.told, "download")?, "/state")), (Ok(false), json!("declined")));
    assert_eq!(at(&last(&seen.told)?, "/missing"), json!([OFFERED_NAME]));
    let refused = scene.run(&wished(OFFERED_NAME), None).ready;
    assert!(matches!(&refused, Err(Fault::Refused(said)) if said.ends_with("give --accept MIT")), "{refused:?}");
    let again = scene.run(&accepted(OFFERED_NAME), None);
    assert_eq!((again.ready, scene.counter.dials.get()), (Ok(true), 2));
    Ok(())
}

fn refusing(_depot: &Depot, _asked: &sift_fetch::transport::Download<'_>) -> Arrival {
    Arrival { answered: Served::Refused(503), body: Box::new(io::empty()) }
}

#[test]
fn an_altered_package_stays_until_a_whole_one_takes_its_place() -> Tested {
    let mut scene = Scene::begin()?;
    scene.run(&first_flags(&scene), None);
    let place = scene.counter.resting_place();
    let pin = scene.counter.depot.entry().files.iter().find(|pin| pin.name.contains("onnx")).ok_or("a graph")?;
    fs::write(place.join(pin.name), "altered")?;
    scene.serving = |depot, asked| Ok(refusing(depot, asked));
    let told = scene.run(&SetupArguments { accept: vec!["MIT".to_owned()], ..verifying() }, None);
    assert_eq!((told.ready, at(&at_step(&told.told, "download")?, "/state")), (Ok(false), json!("failed")));
    assert_eq!(fs::read(place.join(pin.name))?, b"altered");
    Ok(())
}

#[test]
fn one_folder_written_in_two_ways_is_one_folder() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&first_flags(&scene), None);
    let other = if cfg!(windows) {
        PathBuf::from(text(&scene.notes()).to_ascii_uppercase())
    } else {
        scene.notes().join("..").join("Harbor Notes")
    };
    let flags =
        SetupArguments { collections: vec![format!("harbor-notes={}", other.display())], ..SetupArguments::default() };
    let seen = scene.run(&flags, None);
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), scene.whole()));
    assert_eq!(at(&at_step(&seen.told, "collection")?, "/state"), json!("kept"));
    Ok(())
}

#[test]
fn the_same_call_after_a_download_that_failed_brings_the_model() -> Tested {
    let mut scene = Scene::begin()?;
    let flags = SetupArguments { model: None, ..first_flags(&scene) };
    scene.serving = |depot, asked| Ok(refusing(depot, asked));
    assert_eq!(scene.run(&flags, None).ready, Ok(false));
    let looking = scene.run(&SetupArguments::default(), None);
    let next = format!("sift setup --model {OFFERED_NAME} --accept MIT");
    let wanted = json!({"step": "ready", "ready": false, "missing": [OFFERED_NAME], "next": next});
    assert_eq!((looking.ready, last(&looking.told)?), (Ok(false), wanted));
    scene.serving = Depot::ask;
    assert_eq!((scene.run(&flags, None).ready, scene.counter.home.read()?), (Ok(true), scene.whole()));
    Ok(())
}

#[test]
fn a_model_that_was_forgone_stays_so_under_the_defaults_and_is_not_proposed_again() -> Tested {
    let scene = Scene::begin()?;
    let flags = SetupArguments { model: None, ..first_flags(&scene) };
    let none = Some(PathBuf::from("none"));
    let without = SetupArguments { model: none.clone(), ranker: none, ..flags.clone() };
    assert_eq!(scene.run(&without, None).ready, Ok(true));
    let settings = scene.counter.home.read()?;
    let asked = SetupArguments::default();
    for (given, answers) in [(&flags, None), (&asked, Some("\n\n\n\n"))] {
        let seen = scene.run(given, answers);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), settings.clone()), "{}", seen.said);
        assert_eq!(at_step(&seen.told, "model")?, json!({"step": "model", "package": null, "state": "kept"}));
    }
    assert_eq!(scene.counter.dials.get(), 0);
    Ok(())
}

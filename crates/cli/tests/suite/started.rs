use std::time::Duration;

use serde_json::{Value, json};
use sift_cli::arguments::{Hardware, SetupArguments};
use sift_engine::fault::Fault;
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_model::formula::Purpose;
use sift_testkit::tiny::TinyModel;

use crate::named::OFFERED_NAME;
use crate::rig::{Tested, at};
use crate::scene::{Loading, Scene, at_step, checking, defaults, kept, last, on, states};
use crate::wheels::libraries_alone;

const LIBRARY: &str = "the model did not start: the runtime library onnxruntime.dll cannot be loaded";

fn ended() -> Value {
    json!({"step": "ready", "ready": false, "missing": [OFFERED_NAME], "next": null})
}

#[test]
fn a_model_that_was_set_is_started_once_and_its_step_says_what_it_runs_on() -> Tested {
    let scene = Scene::begin()?;
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready, seen.loads), (Ok(true), vec![Duration::from_mins(12)]));
    let told =
        json!({"step": "start", "package": OFFERED_NAME, "device": "the processor", "state": "done", "elapsed_ms": 0});
    assert_eq!(at_step(&seen.told, "start")?, told);
    Ok(())
}

#[test]
fn a_model_that_does_not_start_leaves_sift_unready_and_its_step_says_why() -> Tested {
    let failing: [(Loading, &str); 5] = [
        (
            |_| Ok(Reply::Loaded(Models { model: ModelStatus::Failed(LIBRARY.to_owned()), ..Models::default() })),
            LIBRARY,
        ),
        (
            |_| Ok(Reply::Loaded(Models { model: ModelStatus::Loading, ..Models::default() })),
            "it is still loading after 12 min",
        ),
        (|_| Ok(Reply::Loaded(Models::default())), "the engine did not start it"),
        (
            |_| Err(Fault::Unreachable("the engine did not open its door".to_owned())),
            "the engine did not open its door",
        ),
        (|_| Ok(Reply::Stopping { note: None }), "the engine answered a load with Stopping { note: None }"),
    ];
    let first = Scene::begin()?;
    for (loading, why) in failing {
        let scene = Scene { loading, ..first.elsewhere()? };
        let seen = scene.run(&defaults(), None);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(false), scene.whole()), "{why}");
        let told = json!({"step": "start", "package": OFFERED_NAME, "state": "failed", "elapsed_ms": 0, "why": why});
        assert_eq!((at_step(&seen.told, "start")?, last(&seen.told)?), (told, ended()));
    }
    Ok(())
}

#[test]
fn every_call_that_a_setup_for_a_named_home_advises_names_that_home() -> Tested {
    let mut scene = Scene { invoked: "sift --home \"second home\"", ..Scene::begin()? };
    scene.loading = |_| {
        let why = "it did not start; sift tries again in 30 s, or at once with `sift sync`".to_owned();
        Ok(Reply::Loaded(Models { model: ModelStatus::Failed(why), ..Models::default() }))
    };
    let seen = scene.run(&on(Hardware::Cpu), Some("\n"));
    let why = "it did not start; sift tries again in 30 s, or at once with `sift --home \"second home\" sync`";
    assert_eq!(at(&at_step(&seen.told, "start")?, "/why"), json!(why));
    assert!(seen.said.ends_with("then run `sift --home \"second home\" setup --verify` again\n"), "{}", seen.said);
    assert!(!seen.said.contains("--home \"second home\" --home"), "{}", seen.said);
    scene.serving = libraries_alone;
    scene.counter.home.write(&kept())?;
    std::fs::remove_dir_all(scene.counter.resting_place())?;
    let next = at(&last(&scene.run(&defaults(), None).told)?, "/next");
    assert_eq!(next, json!("sift --home \"second home\" setup"));
    Ok(())
}

#[test]
fn a_person_is_told_that_the_models_start_and_what_to_do_where_one_does_not() -> Tested {
    let mut scene = Scene::begin()?;
    scene.loading =
        |_| Ok(Reply::Loaded(Models { model: ModelStatus::Failed(LIBRARY.to_owned()), ..Models::default() }));
    let seen = scene.run(&SetupArguments::default(), Some("\n\n"));
    assert_eq!(seen.ready, Ok(false));
    let said = format!(
        "\n4 of 5  Starting the models\n  tiny-offered does not run: {LIBRARY}\n\n5 of 5  sift is not whole yet\n  \
         A model it is set to use does not run, as its line above says. Words are found without it; mend that, then run \
         `sift setup --verify` again\n"
    );
    assert!(seen.said.ends_with(&said), "{}", seen.said);
    Ok(())
}

#[test]
fn a_ranking_model_is_started_too_and_a_second_run_starts_what_is_kept() -> Tested {
    let mut scene = Scene::offering(TinyModel::Ranker, Purpose::Ranking)?;
    let first = scene.run(&defaults(), None);
    assert_eq!((first.ready, first.loads.len()), (Ok(true), 1));
    scene.loading =
        |_| Ok(Reply::Loaded(Models { ranker: ModelStatus::Failed(LIBRARY.to_owned()), ..Models::default() }));
    let again = scene.run(&SetupArguments::default(), None);
    assert_eq!((again.ready, again.loads.len()), (Ok(false), 1));
    assert_eq!(last(&again.told)?, ended());
    Ok(())
}

#[test]
fn a_check_starts_no_model_and_so_does_not_say_that_sift_is_ready() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&defaults(), None);
    let seen = scene.run(&checking(SetupArguments::default()), None);
    assert_eq!((seen.ready, seen.loads.len()), (Ok(false), 0));
    let told = json!({"step": "start", "package": OFFERED_NAME, "state": "wanted"});
    assert_eq!(at_step(&seen.told, "start")?, told);
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": [], "next": null}));
    Ok(())
}

#[test]
fn a_model_that_is_not_here_whole_is_not_started() -> Tested {
    let scene = Scene { serving: libraries_alone, ..Scene::begin()? };
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready, seen.loads.len()), (Ok(false), 0));
    assert_eq!(states(&seen.told)?.last(), Some(&json!(["ready", null])));
    Ok(())
}

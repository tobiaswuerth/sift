use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use sift_cli::arguments::{Caution, SetupArguments};
use sift_engine::fault::Fault;
use sift_engine::reply::{ModelStatus, Models, Reply, Synced};
use sift_model::formula::Purpose;
use sift_testkit::tiny::TinyModel;

use crate::named::OFFERED_NAME;
use crate::rig::{Tested, at, text};
use crate::scene::{Answering, Loading, Scene, accepted, at_step, first_flags, last, states};

const LIBRARY: &str = "the model did not start: the runtime library onnxruntime.dll cannot be loaded";

fn ended() -> Value {
    json!({"step": "ready", "ready": false, "missing": [OFFERED_NAME], "next": null})
}

#[test]
fn a_model_that_was_set_is_started_once_and_its_step_says_what_it_runs_on() -> Tested {
    let scene = Scene::begin()?;
    let seen = scene.run(&first_flags(&scene), None);
    assert_eq!((seen.ready, seen.loads), (Ok(true), vec![Duration::from_mins(10)]));
    let told = json!({"step": "start", "package": OFFERED_NAME, "device": "cpu", "state": "done"});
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
            "it is still loading after 10 min",
        ),
        (|_| Ok(Reply::Loaded(Models::default())), "the engine did not start it"),
        (
            |_| Err(Fault::Unreachable("the engine did not open its door".to_owned())),
            "the engine did not open its door",
        ),
        (|_| Ok(Reply::Stopping), "the engine answered a load with Stopping"),
    ];
    for (loading, why) in failing {
        let mut scene = Scene::begin()?;
        scene.loading = loading;
        let seen = scene.run(&first_flags(&scene), None);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(false), scene.whole()), "{why}");
        assert_eq!(at(&at_step(&seen.told, "sync")?, "/state"), json!("done"));
        let told = json!({"step": "start", "package": OFFERED_NAME, "state": "failed", "why": why});
        assert_eq!((at_step(&seen.told, "start")?, last(&seen.told)?), (told, ended()));
    }
    Ok(())
}

#[test]
fn a_sync_that_a_stop_ended_or_that_got_no_answer_is_followed_by_no_load_that_would_start_another_engine() -> Tested {
    const STOPPED: &str = "the engine stopped while a sync was running: run `sift sync` again to finish it";
    let ended: [(Answering, usize); 4] = [
        (|names| Ok(Reply::Synced(vec![Synced::failed(&names.concat(), STOPPED)])), 0),
        (|_| Err(Fault::Failed("the engine was stopped before it answered this call".to_owned())), 0),
        (|_| Err(Fault::Unreachable("the engine did not open its door".to_owned())), 0),
        (|names| Ok(Reply::Synced(vec![Synced::failed(&names.concat(), "the disk is full")])), 1),
    ];
    for (answering, loads) in ended {
        let mut scene = Scene::begin()?;
        scene.answering = answering;
        let seen = scene.run(&first_flags(&scene), None);
        assert_eq!((seen.ready, seen.loads.len()), (Ok(false), loads), "{}", seen.told);
        assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": [], "next": "sift sync"}));
    }
    Ok(())
}

#[test]
fn every_call_that_a_setup_for_a_named_home_advises_names_that_home() -> Tested {
    let mut scene = Scene::begin()?;
    scene.invoked = "sift --home \"D:\\second home\"";
    scene.loading = |_| {
        let why = "it did not start; sift tries again in 30 s, or at once with `sift sync`".to_owned();
        Ok(Reply::Loaded(Models { model: ModelStatus::Failed(why), ..Models::default() }))
    };
    let seen = scene.run(&first_flags(&scene), None);
    let why = "it did not start; sift tries again in 30 s, or at once with `sift --home \"D:\\second home\" sync`";
    assert_eq!(at(&at_step(&seen.told, "start")?, "/why"), json!(why));
    let other = scene.folder.path().join("other");
    fs::create_dir(&other)?;
    let answers = format!("{}\nharbor-notes\nmore\n\n\n\n\n", text(&other));
    let asked = scene.run(&SetupArguments::default(), Some(&answers));
    let advice = "point it there with `sift --home \"D:\\second home\" move harbor-notes FOLDER`";
    assert!(asked.said.contains(advice), "{}", asked.said);
    assert!(!asked.said.contains("--home \"D:\\second home\" --home"), "{}", asked.said);
    Ok(())
}

#[test]
fn a_person_is_told_that_the_models_start_and_what_to_do_where_one_does_not() -> Tested {
    let mut scene = Scene::begin()?;
    scene.loading =
        |_| Ok(Reply::Loaded(Models { model: ModelStatus::Failed(LIBRARY.to_owned()), ..Models::default() }));
    let seen = scene.run(&SetupArguments::default(), Some("NOTES\n\n\n\n\n\nyes\n"));
    assert_eq!(seen.ready, Ok(false));
    let said = "Starting the models once to see that they run, which may take minutes: tiny-offered\nsift is not \
                whole yet: a model it is set to use does not run, as its line above says. Words are found without it; \
                mend that, then run `sift setup` again\n";
    assert!(seen.said.ends_with(said), "{}", seen.said);
    Ok(())
}

#[test]
fn a_ranking_model_is_started_too_and_a_second_run_starts_what_is_kept() -> Tested {
    let mut scene = Scene::offering(TinyModel::Ranker, Purpose::Ranking)?;
    let ranker = SetupArguments { model: None, ranker: Some(PathBuf::from(OFFERED_NAME)), ..accepted("none") };
    let first = scene.run(&SetupArguments { defaults: true, ..ranker }, None);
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
    scene.run(&first_flags(&scene), None);
    let checking = SetupArguments { caution: Caution { check: true, verify: false }, ..SetupArguments::default() };
    let seen = scene.run(&checking, None);
    assert_eq!((seen.ready, seen.loads.len()), (Ok(false), 0));
    let told = json!({"step": "start", "package": OFFERED_NAME, "state": "wanted"});
    assert_eq!(at_step(&seen.told, "start")?, told);
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": [], "next": null}));
    Ok(())
}

#[test]
fn a_model_that_is_not_here_whole_is_not_started() -> Tested {
    let scene = Scene::begin()?;
    let declined = SetupArguments { accept: Vec::new(), ..first_flags(&scene) };
    let seen = scene.run(&declined, None);
    assert_eq!((seen.ready, seen.loads.len()), (Ok(false), 0));
    assert_eq!(states(&seen.told)?.last(), Some(&json!(["ready", null])));
    Ok(())
}

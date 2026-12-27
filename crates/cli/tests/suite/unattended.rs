use std::collections::BTreeMap;
use std::fs;

use serde_json::{Value, json};
use sift_cli::arguments::{Hardware, SetupArguments};
use sift_engine::changes::change;
use sift_engine::config::{Config, ModelChoice, Origin, Remote, Secret, WorkerAt};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::named::OFFERED_NAME;
use crate::rig::{Tested, at, text};
use crate::scene::{Scene, at_step, checking, defaults, kept, last, on, published, states};
use crate::wheels::{gpu, libraries_alone, served};

const WORKER: &str = "tok@models.example.org:7000";

#[test]
fn an_agent_is_refused_until_it_says_what_runs_the_models_and_nothing_is_changed() -> Tested {
    let scene = Scene { gpu: Ok(gpu(24, "sm89")), ..Scene::begin()? };
    let refused = scene.run(&SetupArguments::default(), None);
    let said = "nobody is here to ask, and nothing was changed: say what runs the models with --device gpu, \
                --device cpu or --worker TOKEN@HOST:PORT, or take what fits this machine with --defaults";
    assert_eq!((refused.ready, refused.told), (Err(Fault::Refused(said.to_owned())), String::new()));
    assert_eq!((scene.counter.dials.get(), scene.counter.home.folder.try_exists()?), (0, false));
    let seen = scene.run(&on(Hardware::Gpu), None);
    assert_eq!((seen.ready, scene.counter.home.read()?.route), (Ok(true), Some(ModelRoute::TensorRt)));
    assert_eq!(seen.said, String::new());
    let again = scene.run(&SetupArguments::default(), None);
    assert_eq!((again.ready, scene.counter.home.read()?.route), (Ok(true), Some(ModelRoute::TensorRt)));
    Ok(())
}

#[test]
fn the_defaults_take_the_fastest_route_that_fits_and_the_processor_where_none_does() -> Tested {
    let cases = [
        (Ok(gpu(24, "sm89")), ModelRoute::TensorRt),
        (Ok(gpu(8, "sm89")), ModelRoute::Rtx),
        (Ok(gpu(1, "sm89")), ModelRoute::Cpu),
        (Err(Fault::Failed("no GPU".to_owned())), ModelRoute::Cpu),
    ];
    for (found, route) in cases {
        let scene = Scene { gpu: found, ..Scene::begin()? };
        assert_eq!((scene.run(&defaults(), None).ready, scene.counter.home.read()?.route), (Ok(true), Some(route)));
    }
    Ok(())
}

#[test]
fn a_ranking_model_is_brought_and_set_like_the_other() -> Tested {
    let scene = Scene::offering(TinyModel::Ranker, Purpose::Ranking)?;
    let seen = scene.run(&defaults(), None);
    let ranker = ModelChoice::Package(scene.counter.resting_place());
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), Config { ranker, ..kept() }));
    assert_eq!(at_step(&seen.told, "ranker")?, json!({"step": "ranker", "package": OFFERED_NAME, "state": "set"}));
    Ok(())
}

#[test]
fn a_check_names_what_would_be_downloaded_and_changes_nothing() -> Tested {
    let scene = Scene::begin()?;
    let wanted = ["libraries", "route", "download", "model"].map(|step| json!([step, "wanted"]));
    let ended = [json!(["ranker", "kept"]), json!(["start", "wanted"]), json!(["ready", null])];
    let whole = [[json!(["home", "kept"])].as_slice(), &wanted, &ended].concat();
    for answers in [None, Some("\n")] {
        let seen = scene.run(&checking(on(Hardware::Cpu)), answers);
        assert_eq!((seen.ready, states(&seen.told)?), (Ok(false), whole.clone()));
        let missing = json!(["ONNX Runtime", OFFERED_NAME]);
        assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": missing, "next": null}));
        let told = answers.map_or_default(|_| {
            "\n3 of 5  What is still to come: 0.1 GB to download, 0.1 GB on the disk\n  ONNX Runtime, tiny-offered\n\n\
             4 of 5  Starting the models\n  tiny-offered would be started once\n\n5 of 5  Nothing was changed\n  That \
             is what setup would do.\n"
        });
        assert!(seen.said.ends_with(told), "{}", seen.said);
        assert!(!scene.counter.home.folder.try_exists()?);
    }
    assert_eq!(scene.counter.dials.get(), 0);
    Ok(())
}

#[test]
fn the_next_step_is_a_first_folder_then_a_sync_and_none_once_all_is_read() -> Tested {
    let scene = Scene::begin()?;
    let next = |seen: &str| last(seen).map(|line| at(&line, "/next"));
    assert_eq!(next(&scene.run(&defaults(), None).told)?, json!("sift add NAME FOLDER"));
    let mut config = scene.counter.home.read()?;
    let (address, token) = ("search.example.org:7000".to_owned(), Secret::new("tok"));
    let remote = Remote { address, token, collection: "laws".to_owned(), certificate: None };
    config.collections.insert("laws".to_owned(), Origin::Remote(remote));
    scene.counter.home.write(&config)?;
    assert_eq!(next(&scene.run(&defaults(), None).told)?, Value::Null);
    config.collections.insert("notes".to_owned(), Origin::Folder(scene.place("notes")));
    scene.counter.home.write(&config)?;
    assert_eq!(next(&scene.run(&defaults(), None).told)?, json!("sift sync"));
    Ok(())
}

#[test]
fn a_new_model_leaves_a_sync_to_do_also_where_every_folder_was_read() -> Tested {
    let scene = Scene::begin()?;
    let (home, folder) = (&scene.counter.home, scene.place("notes"));
    let collections = BTreeMap::from([("notes".to_owned(), Origin::Folder(folder.clone()))]);
    home.write(&Config { collections, ..kept() })?;
    published(home, "notes", &folder)?;
    let nexts = [(), ()].map(|()| last(&scene.run(&defaults(), None).told).map(|line| at(&line, "/next")));
    let [first, second] = nexts;
    assert_eq!((first?, second?), (json!("sift sync"), Value::Null));
    Ok(())
}

#[test]
fn a_model_folder_that_the_settings_name_is_kept_and_so_is_a_model_that_was_forgone() -> Tested {
    let scene = Scene::begin()?;
    let folder = packaged(&scene.place("own"), TinyModel::Qwen3Mha)?;
    let shown = text(&folder).replace(&text(scene.folder.path()), "PLACE");
    for (model, package) in [(ModelChoice::Package(folder), Value::String(shown)), (ModelChoice::Without, Value::Null)]
    {
        let set = Config { model, ..kept() };
        scene.counter.home.write(&set)?;
        let seen = scene.run(&defaults(), None);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), set));
        let told = at_step(&seen.told, "model")?;
        assert_eq!((at(&told, "/package"), at(&told, "/state")), (package, json!("kept")));
    }
    assert_eq!(scene.counter.dials.get(), 1);
    Ok(())
}

#[test]
fn a_model_on_a_worker_keeps_that_worker() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&defaults(), None);
    let set = Config { worker: Some(WorkerAt::parse(WORKER)?), ..scene.whole() };
    scene.counter.home.write(&set)?;
    assert_eq!((scene.run(&defaults(), None).ready, scene.counter.home.read()?), (Ok(true), set));
    Ok(())
}

#[test]
fn a_model_that_was_turned_off_while_setup_ran_stays_off() -> Tested {
    let off = |home: &Home| {
        change(home, |config| {
            config.model = ModelChoice::Without;
            Ok(())
        })
    };
    let scene = Scene { meanwhile: off, ..Scene::begin()? };
    let seen = scene.run(&defaults(), None);
    assert_eq!(scene.counter.home.read()?, Config { model: ModelChoice::Without, ..kept() });
    assert_eq!(at_step(&seen.told, "model")?, json!({"step": "model", "package": null, "state": "kept"}));
    Ok(())
}

#[test]
fn a_worker_written_by_hand_is_kept_when_the_package_it_runs_is_set() -> Tested {
    let scene = Scene::begin()?;
    let written = Config { worker: Some(WorkerAt::parse(WORKER)?), ..kept() };
    scene.counter.home.write(&written)?;
    let wanted = Config { worker: written.worker, ..scene.whole() };
    assert_eq!((scene.run(&defaults(), None).ready, scene.counter.home.read()?), (Ok(true), wanted));
    Ok(())
}

#[test]
fn a_package_that_is_here_but_not_set_is_set_without_a_request() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&defaults(), None);
    let dials = scene.counter.dials.get();
    scene.counter.home.write(&kept())?;
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), scene.whole()));
    assert_eq!(at_step(&seen.told, "model")?, json!({"step": "model", "package": OFFERED_NAME, "state": "set"}));
    assert_eq!(scene.counter.dials.get(), dials);
    Ok(())
}

#[test]
fn a_model_folder_that_is_gone_is_told_and_the_rest_is_set_up() -> Tested {
    let scene = Scene::begin()?;
    let folder = packaged(&scene.place("own"), TinyModel::Qwen3Mha)?;
    let set = Config { model: ModelChoice::Package(folder.clone()), ..Config::default() };
    scene.counter.home.write(&set)?;
    fs::remove_dir_all(&folder)?;
    let seen = scene.run(&on(Hardware::Cpu), Some("\n"));
    let steps = [["libraries", "brought"], ["route", "set"], ["model", "failed"], ["ranker", "kept"]];
    let wanted: Vec<Value> = steps.into_iter().map(|step| json!(step)).collect();
    assert_eq!((seen.ready, states(&seen.told)?.get(1..5)), (Ok(false), Some(wanted.as_slice())));
    let model = at_step(&seen.told, "model")?;
    let advice = ": set another with `sift model FOLDER`, or take `package` out of `[model]`";
    assert!(at(&model, "/why").as_str().is_some_and(|why| why.ends_with(advice)), "{model}");
    let ended = "\n5 of 5  sift is not whole yet\n  A model it is set to use cannot be used, as its line above says. \
                 Words are found without it.\n";
    assert!(seen.said.ends_with(ended), "{}", seen.said);
    let missing = json!([text(&folder)]);
    let last = last(&seen.told)?;
    assert_eq!([at(&last, "/ready"), at(&last, "/next")], [json!(false), Value::Null]);
    assert_eq!(missing.as_array().map(Vec::len), at(&last, "/missing").as_array().map(Vec::len));
    assert_eq!(scene.counter.home.read()?, Config { route: Some(ModelRoute::Cpu), ..set });
    Ok(())
}

#[test]
fn a_provided_package_that_is_gone_is_brought_again() -> Tested {
    let scene = Scene::begin()?;
    scene.run(&defaults(), None);
    fs::remove_dir_all(scene.counter.resting_place())?;
    let seen = scene.run(&SetupArguments::default(), None);
    assert_eq!((seen.ready, at(&at_step(&seen.told, "download")?, "/state")), (Ok(true), json!("brought")));
    assert_eq!(states(&seen.told)?.get(4), Some(&json!(["model", "kept"])));
    assert_eq!(scene.counter.home.read()?, scene.whole());
    Ok(())
}

#[test]
fn an_address_that_refuses_leaves_what_came_and_the_same_call_ends_the_setup() -> Tested {
    let mut scene = Scene { serving: libraries_alone, ..Scene::begin()? };
    let seen = scene.run(&on(Hardware::Cpu), Some("\n"));
    let wanted = json!({"step": "ready", "ready": false, "missing": [OFFERED_NAME], "next": "sift setup"});
    assert_eq!((seen.ready, last(&seen.told)?), (Ok(false), wanted));
    let ended = "\n5 of 5  sift is not whole yet\n  tiny-offered could not be brought, as the lines above say why. What \
                 came is kept; `sift setup` goes on from there\n";
    assert!(seen.said.ends_with(ended), "{}", seen.said);
    let refused = at_step(&seen.told, "download")?;
    let told = format!("\n  tiny-offered could not be brought: {}\n", at(&refused, "/why").as_str().ok_or("why")?);
    assert!(seen.said.contains(&told), "{}", seen.said);
    assert_eq!(scene.counter.home.read()?, kept());
    scene.serving = served;
    assert_eq!(
        (scene.run(&SetupArguments::default(), None).ready, scene.counter.home.read()?),
        (Ok(true), scene.whole())
    );
    Ok(())
}

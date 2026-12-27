use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use serde_json::json;
use sift_cli::arguments::{Away, Hardware, SetupArguments};
use sift_engine::changes::change;
use sift_engine::config::{Config, ModelChoice, WorkerAt};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_model::formula::Purpose;
use sift_model::libraries::ModelRoute;
use sift_testkit::tiny::{TinyModel, packaged};
use sift_testkit::vouched::papers_in;

use crate::meaning::modelled;
use crate::named::OFFERED_NAME;
use crate::rig::{Tested, at, json as json_of, sift, text};
use crate::scene::{Scene, at_step, checking, defaults, last, on, states};
use crate::setup::lines;
use crate::wheels::{gpu, libraries_alone};

const WORKER: &str = "tok@models.example.org:7000";
const ADDRESS: &str = "models.example.org:7000";
const STARTED_THERE: &str = "runs on the worker at models.example.org:7000, which that machine starts with `sift-model \
                             --package FOLDER --listen HOST:7000 --token TOKEN --certificate FILE --key FILE`; \
                             `sift-model fetch tiny-offered --to FOLDER` brings the package there";

const PROGRAM: &str = "`sift-model --package FOLDER --listen HOST:7000 --token TOKEN --certificate FILE --key FILE`";
const UNREACHED: &str = "the model did not start: the model worker models.example.org:7000 could not be reached";
const WRONG_TOKEN: &str = "the model did not start: the worker token is wrong";

const fn away(model: ModelStatus) -> Reply {
    Reply::Loaded(Models { model, ranker: ModelStatus::Unset })
}

fn at_worker(worker: &str) -> SetupArguments {
    let away = Away { worker: Some(worker.to_owned()), ..Away::default() };
    SetupArguments { away, ..SetupArguments::default() }
}

fn stationed(scene: &Scene) -> Result<Config, Fault> {
    let model = ModelChoice::Package(scene.counter.resting_place());
    Ok(Config { model, worker: Some(WorkerAt::parse(WORKER)?), ..Config::default() })
}

fn files_under(folder: &Path) -> Result<Vec<String>, std::io::Error> {
    let mut names = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.path().is_dir() {
            names.extend(files_under(&entry.path())?);
        } else {
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
    }
    names.sort_unstable();
    Ok(names)
}

fn equipped() -> Result<Scene, Box<dyn std::error::Error>> {
    Ok(Scene { gpu: Ok(gpu(24, "sm89")), ..Scene::begin()? })
}

#[test]
fn a_worker_given_by_a_flag_is_set_and_only_the_recipe_and_the_tokenizer_come_here() -> Tested {
    let scene = equipped()?;
    let seen = scene.run(&at_worker(WORKER), None);
    assert_eq!((seen.ready.clone(), scene.counter.home.read()?), (Ok(true), stationed(&scene)?), "{}", seen.told);
    assert_eq!(files_under(&scene.counter.resting_place())?, ["package.json", "tokenizer.json"]);
    assert!(!scene.counter.home.folder.join(RUNTIMES).try_exists()?);
    let model = json!({"step": "model", "package": OFFERED_NAME, "state": "set", "why": STARTED_THERE});
    assert_eq!(at_step(&seen.told, "model")?, model);
    let steps = ["home", "download", "model", "ranker", "start", "ready"].map(|step| json!(step));
    assert_eq!(states(&seen.told)?.iter().map(|line| at(line, "/0")).collect::<Vec<_>>(), steps);
    let pins = scene.counter.depot.entry().words().map(|pin| pin.length).sum::<u64>();
    assert_eq!(at(&at_step(&seen.told, "download")?, "/bytes"), json!(pins));
    assert!(!seen.told.contains("tok@") && !seen.said.contains("tok@"), "{}", seen.told);
    Ok(())
}

#[test]
fn a_second_run_keeps_the_worker_that_was_chosen_and_brings_nothing() -> Tested {
    let scene = equipped()?;
    scene.run(&at_worker(WORKER), None);
    let (dials, before) = (scene.counter.dials.get(), scene.counter.home.read()?);
    for (flags, answers) in [
        (SetupArguments::default(), None),
        (defaults(), None),
        (at_worker(WORKER), None),
        (SetupArguments::default(), Some("\n\n")),
    ] {
        let again = scene.run(&flags, answers);
        assert_eq!((again.ready, at(&at_step(&again.told, "model")?, "/state")), (Ok(true), json!("kept")));
        assert_eq!((scene.counter.dials.get(), scene.counter.home.read()?), (dials, before.clone()), "{flags:?}");
    }
    Ok(())
}

#[test]
fn a_person_chooses_a_worker_first_and_types_its_address_with_its_token() -> Tested {
    let scene = equipped()?;
    fs::create_dir(scene.place("papers"))?;
    let certificate = papers_in(&scene.place("papers"))?.certificate;
    let answers =
        format!("3\nmodels.example.org:7000\ntok@models.example.org\n{WORKER}\ngone.pem\n{}\n\n", text(&certificate));
    let seen = scene.run(&SetupArguments::default(), Some(&answers));
    assert_eq!(seen.ready, Ok(true), "{}", seen.said);
    let wanted = Config { worker_certificate: Some(certificate), ..stationed(&scene)? };
    assert_eq!(scene.counter.home.read()?, wanted);
    for told in [
        "1 of 5  What runs the models?\n",
        "  3  a worker       on another machine, which holds the models; this one gets none\n",
        "  The worker of the embedding model, as TOKEN@HOST:PORT: ",
        "  `models.example.org:7000` names no worker: write it as token@host:port\n",
        "  `models.example.org` is no address: write HOST:PORT, as 127.0.0.1:7461\n",
        "  `--certificate`: ",
        "\n2 of 5  Where should sift keep its data?\n",
        "\n3 of 5  Downloading ",
        "\n4 of 5  Starting the models\n  tiny-offered runs on the processor: that of the worker at models.example.org:7000\n",
        "\n  Runs on    the worker at models.example.org:7000\n",
    ] {
        assert!(seen.said.contains(told), "{told}: {}", seen.said);
    }
    assert!(seen.said.contains(&format!("  {OFFERED_NAME} {STARTED_THERE}\n")), "{}", seen.said);
    let again = scene.run(&SetupArguments::default(), Some("\n\n"));
    let kept = format!("  keep  as it is set: the embedding model on the worker at {ADDRESS}\n  Your choice [keep]: ");
    assert!(again.said.contains(&kept), "{}", again.said);
    assert_eq!((again.ready, scene.counter.home.read()?), (Ok(true), wanted));
    Ok(())
}

#[test]
fn a_worker_that_is_kept_goes_along_to_another_folder() -> Tested {
    let scene = equipped()?;
    scene.run(&at_worker(WORKER), None);
    let place = scene.place("data");
    let seen = scene.run(&SetupArguments::default(), Some(&format!("keep\n{}\n", text(&place))));
    let moved = scene.housed(&place).read()?;
    let worker = Some(WorkerAt::parse(WORKER)?);
    assert_eq!((seen.ready, moved.worker, moved.route), (Ok(true), worker, None), "{}", seen.said);
    Ok(())
}

#[test]
fn a_model_that_comes_back_to_this_machine_is_brought_whole_and_its_worker_goes() -> Tested {
    for (flags, answers) in [(on(Hardware::Cpu), None), (SetupArguments::default(), Some("2\n\n"))] {
        let scene = equipped()?;
        scene.run(&at_worker(WORKER), None);
        let seen = scene.run(&flags, answers);
        assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), scene.whole()), "{}", seen.told);
        let model = json!({"step": "model", "package": OFFERED_NAME, "state": "set"});
        assert_eq!(at_step(&seen.told, "model")?, model);
        for pin in scene.counter.depot.entry().files {
            let held = fs::read(scene.counter.resting_place().join(pin.name))?;
            assert_eq!(held, scene.counter.depot.bytes(pin.name)?, "{}", pin.name);
        }
    }
    Ok(())
}

#[test]
fn a_model_that_could_not_be_brought_back_stays_on_its_worker_and_the_next_call_says_the_device() -> Tested {
    let mut scene = Scene::begin()?;
    scene.run(&at_worker(WORKER), None);
    scene.serving = libraries_alone;
    let seen = scene.run(&on(Hardware::Cpu), None);
    assert_eq!((seen.ready, at(&last(&seen.told)?, "/next")), (Ok(false), json!("sift setup --device cpu")));
    assert_eq!(scene.counter.home.read()?.worker, Some(WorkerAt::parse(WORKER)?));
    Ok(())
}

#[test]
fn a_worker_whose_package_could_not_be_brought_is_kept_for_the_next_call() -> Tested {
    let mut scene = Scene { serving: libraries_alone, ..Scene::begin()? };
    let seen = scene.run(&at_worker(WORKER), None);
    assert_eq!((seen.ready, at(&last(&seen.told)?, "/next")), (Ok(false), json!("sift setup")));
    scene.serving = crate::wheels::served;
    let again = scene.run(&SetupArguments::default(), None);
    assert_eq!((again.ready, scene.counter.home.read()?), (Ok(true), stationed(&scene)?));
    Ok(())
}

#[test]
fn a_worker_that_does_not_answer_yet_is_kept_and_setup_ends_well_and_says_what_to_start_there() -> Tested {
    let scene = Scene { loading: |_| Ok(away(ModelStatus::Unanswered(UNREACHED.to_owned()))), ..Scene::begin()? };
    let seen = scene.run(&at_worker(WORKER), None);
    let why = format!("the worker at {ADDRESS} does not answer yet: start there {PROGRAM} ({UNREACHED})");
    let start = json!({"step": "start", "package": OFFERED_NAME, "state": "awaited", "elapsed_ms": 0, "why": why});
    assert_eq!(at_step(&seen.told, "start")?, start);
    let ready = json!({"step": "ready", "ready": true, "missing": [], "next": "sift add NAME FOLDER"});
    assert_eq!((seen.ready, last(&seen.told)?), (Ok(true), ready));
    assert_eq!(scene.counter.home.read()?, stationed(&scene)?);
    let again = scene.run(&SetupArguments::default(), Some("\n\n"));
    let said = format!("\n4 of 5  Starting the models\n  {OFFERED_NAME} waits: {why}\n\n5 of 5  sift is ready\n");
    assert!(again.said.contains(&said), "{}", again.said);
    assert_eq!((again.ready, scene.counter.home.read()?), (Ok(true), stationed(&scene)?));
    Ok(())
}

#[test]
fn a_worker_that_answers_and_refuses_leaves_setup_unready_with_the_reason() -> Tested {
    let refusing = |_| Ok(away(ModelStatus::Failed(WRONG_TOKEN.to_owned())));
    let scene = Scene { loading: refusing, ..Scene::begin()? };
    let seen = scene.run(&at_worker(WORKER), None);
    let start =
        json!({"step": "start", "package": OFFERED_NAME, "state": "failed", "elapsed_ms": 0, "why": WRONG_TOKEN});
    assert_eq!(at_step(&seen.told, "start")?, start);
    assert_eq!((seen.ready, at(&last(&seen.told)?, "/missing")), (Ok(false), json!([OFFERED_NAME])));
    assert_eq!(scene.counter.home.read()?, stationed(&scene)?);
    Ok(())
}

#[test]
fn a_model_of_ones_own_goes_to_a_worker_and_no_package_is_named_to_fetch_there() -> Tested {
    let scene = Scene::begin()?;
    fs::create_dir(scene.place("own"))?;
    let model = ModelChoice::Package(packaged(&scene.place("own"), TinyModel::Qwen3Mha)?);
    scene.counter.home.write(&Config { model: model.clone(), ..Config::default() })?;
    let seen = scene.run(&at_worker(WORKER), None);
    let why = format!("runs on the worker at {ADDRESS}, which that machine starts with {PROGRAM}");
    assert_eq!(at(&at_step(&seen.told, "model")?, "/why"), json!(why));
    let wanted = Config { model, ..stationed(&scene)? };
    assert_eq!((seen.ready, scene.counter.home.read()?, scene.counter.dials.get()), (Ok(true), wanted, 0));
    Ok(())
}

#[test]
fn a_person_is_asked_for_the_worker_of_the_ranking_model_by_that_name() -> Tested {
    let scene = Scene::offering(TinyModel::Ranker, Purpose::Ranking)?;
    let seen = scene.run(&SetupArguments::default(), Some(&format!("worker\n{WORKER}\n\n\n")));
    assert!(seen.said.contains("\n  The worker of the ranking model, as TOKEN@HOST:PORT: "), "{}", seen.said);
    assert_eq!((seen.ready, scene.counter.home.read()?.ranker_worker), (Ok(true), Some(WorkerAt::parse(WORKER)?)));
    Ok(())
}

#[test]
fn the_command_ends_with_success_where_nobody_listens_at_the_worker_yet() -> Tested {
    let (kit, model) = modelled()?;
    sift(&kit.home, &["model", &model])?;
    let settings = fs::read_to_string(kit.home.join("sift.toml"))?;
    fs::write(kit.home.join("sift.toml"), format!("{settings}\n[ranker]\npackage = \"none\"\n"))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    drop(listener);
    let certificate = text(&papers_in(&kit.root)?.certificate);
    let set = sift(&kit.home, &["setup", "--worker", &format!("tok@{address}"), "--certificate", &certificate])?;
    let told = lines(&set)?;
    let start = told.iter().find(|line| at(line, "/step") == json!("start")).ok_or("the start")?;
    let why = at(start, "/why").as_str().unwrap_or_default().to_owned();
    let begun = format!("the worker at {address} does not answer yet: start there `sift-model --package FOLDER ");
    assert!(why.starts_with(&begun), "{start}");
    assert_eq!((at(start, "/state"), set.status.code()), (json!("awaited"), Some(0)), "{told:?}");
    let status = json_of(&sift(&kit.home, &["status"])?)?;
    let shown = format!("no answer yet: the model did not start: the model worker {address} could not be reached: ");
    assert!(at(&status, "/model").as_str().is_some_and(|said| said.starts_with(&shown)), "{status}");
    Ok(())
}

#[test]
fn a_check_with_a_worker_names_the_little_that_would_come_and_changes_nothing() -> Tested {
    let scene = equipped()?;
    let seen = scene.run(&checking(at_worker(WORKER)), Some("\n"));
    assert_eq!(at(&last(&seen.told)?, "/missing"), json!([OFFERED_NAME]));
    let model = json!({"step": "model", "package": OFFERED_NAME, "state": "wanted", "why": STARTED_THERE});
    assert_eq!((seen.ready, at_step(&seen.told, "model")?), (Ok(false), model));
    assert!(seen.said.contains("\n1 of 5  Another machine runs the models\n"), "{}", seen.said);
    assert_eq!((scene.counter.dials.get(), scene.counter.home.folder.try_exists()?), (0, false));
    Ok(())
}

#[test]
fn a_worker_that_is_not_well_formed_or_does_not_fit_the_settings_is_refused_and_nothing_changes() -> Tested {
    let scene = Scene::begin()?;
    let lacking = "one sift-model runs one model, and the embedding model has no worker yet: name its own with --worker \
                   TOKEN@HOST:PORT, or leave that model out with `sift model --none`";
    let unwanted = "--ranker-worker names a worker, and this sift is set to use no ranking model: leave --ranker-worker \
                    out, or take `package` out of `[ranker]`";
    let shared = "one sift-model runs one model, and `models.example.org:7000` is named for both: start one for each on \
                  the other machine, on a port of its own";
    let other = || Some("tok@models.example.org:7001".to_owned());
    let cases = [
        (
            Away { worker: Some(ADDRESS.to_owned()), ..Away::default() },
            "`models.example.org:7000` names no worker: write it as token@host:port",
        ),
        (
            Away { worker: Some("tok@models.example.org".to_owned()), ..Away::default() },
            "`models.example.org` is no address: write HOST:PORT, as 127.0.0.1:7461",
        ),
        (Away { ranker_worker: other(), ..Away::default() }, lacking),
        (Away { worker: Some(WORKER.to_owned()), ranker_worker: other(), certificate: None }, unwanted),
        (Away { worker: Some(WORKER.to_owned()), ranker_worker: Some(WORKER.to_owned()), certificate: None }, shared),
        (
            Away { certificate: Some(PathBuf::from("papers.pem")), ..Away::default() },
            "--certificate vouches for a worker, and none is named: give --worker TOKEN@HOST:PORT too",
        ),
    ];
    for (away, said) in cases {
        let refused = scene.run(&SetupArguments { away, ..defaults() }, None);
        assert_eq!((refused.ready, refused.told), (Err(Fault::Refused(said.to_owned())), String::new()));
    }
    assert_eq!((scene.counter.dials.get(), scene.counter.home.folder.try_exists()?), (0, false));
    Ok(())
}

#[test]
fn a_ranking_model_runs_on_a_worker_of_its_own() -> Tested {
    let scene = Scene::offering(TinyModel::Ranker, Purpose::Ranking)?;
    let away = Away { ranker_worker: Some(WORKER.to_owned()), ..Away::default() };
    let seen = scene.run(&SetupArguments { away, ..SetupArguments::default() }, None);
    let ranker = ModelChoice::Package(scene.counter.resting_place());
    let wanted = Config { ranker, ranker_worker: Some(WorkerAt::parse(WORKER)?), ..Config::default() };
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), wanted));
    assert_eq!(files_under(&scene.counter.resting_place())?, ["package.json", "tokenizer.json"]);
    Ok(())
}

#[test]
fn a_reading_model_that_runs_here_still_gets_its_runtime_beside_a_worker() -> Tested {
    let scene = Scene::begin()?;
    let reader = ModelChoice::Package(scene.place("reader"));
    scene.counter.home.write(&Config { reader: reader.clone(), ..Config::default() })?;
    let seen = scene.run(&at_worker(WORKER), None);
    let wanted = Config { reader, route: Some(ModelRoute::Cpu), ..stationed(&scene)? };
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), wanted));
    assert_eq!(scene.brought(ModelRoute::Cpu)?.len(), 1);
    Ok(())
}

#[test]
fn a_worker_that_was_changed_while_setup_ran_stays_as_it_was_changed() -> Tested {
    let other = |home: &Home| {
        change(home, |config| {
            config.worker = Some(WorkerAt::parse("tok@other.example.org:7000")?);
            Ok(())
        })
    };
    let mut scene = equipped()?;
    scene.run(&at_worker(WORKER), None);
    scene.meanwhile = other;
    let seen = scene.run(&on(Hardware::Gpu), None);
    assert_eq!(scene.counter.home.read()?.worker, Some(WorkerAt::parse("tok@other.example.org:7000")?));
    let model = at_step(&seen.told, "model")?;
    let place =
        at(&model, "/why").as_str().is_some_and(|why| why.starts_with("runs on the worker at other.example.org"));
    assert_eq!((at(&model, "/state"), place), (json!("kept"), true), "{model}");
    Ok(())
}

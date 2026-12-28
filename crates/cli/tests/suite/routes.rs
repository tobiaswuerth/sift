use std::fs;
use std::io;
use std::path::PathBuf;

use serde_json::json;
use sift_cli::arguments::{Hardware, SetupArguments};
use sift_engine::changes::change;
use sift_engine::config::Config;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::home::RUNTIMES;
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_fetch::transport::{Arrival, Download, Served, Unreached};
use sift_model::gpu::Gpu;
use sift_model::libraries::ModelRoute;
use sift_store::lock::Lock;
use sift_testkit::depot::Depot;

use crate::rig::{Tested, at};
use crate::scene::{NO_GPU, Scene, at_step, checking, defaults, last, on, states, verifying};
use crate::wheels::{gpu, served};

const LARGE: u64 = 24;
pub(crate) const SMALL: u64 = 8;

pub(crate) fn with(gigabytes: u64) -> Result<Scene, Box<dyn std::error::Error>> {
    Ok(Scene { gpu: Ok(gpu(gigabytes, "sm89")), ..Scene::begin()? })
}

fn only(scene: &Scene, route: ModelRoute) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let [folder] = scene.brought(route)?.try_into().map_err(|found| format!("one folder: {found:?}"))?;
    Ok(folder)
}

#[test]
fn without_a_usable_gpu_none_is_offered_and_the_processor_is_proposed_with_the_reason() -> Tested {
    let old = Gpu { driver: "472.12".to_owned(), ..gpu(SMALL, "sm89") };
    let amiss = "tensorrt is not offered: the GPU's driver is 472.12, and it needs 580 or a newer one; rtx is not \
                 offered: the GPU's driver is 472.12, and it needs 580.88 or a newer one";
    let first = Scene::begin()?;
    for (found, why) in [(Err(Fault::Failed(NO_GPU.to_owned())), NO_GPU), (Ok(old), amiss)] {
        let wanted = json!({"step": "route", "route": "cpu", "state": "set", "why": why});
        let mut scene = Scene { gpu: found.clone(), ..first.elsewhere()? };
        let asked = scene.run(&SetupArguments::default(), Some("\n\n"));
        let told = format!("  No GPU of this machine runs the models: {why}.\n  1  the processor  ");
        assert!(asked.said.contains(&told) && !asked.said.contains("the GPU  "), "{}", asked.said);
        assert_eq!((asked.ready, at_step(&asked.told, "route")?), (Ok(true), wanted.clone()));
        let other = Scene { gpu: found, ..first.elsewhere()? };
        assert_eq!(at_step(&other.run(&defaults(), None).told, "route")?, wanted);
        scene.gpu = Ok(gpu(LARGE, "sm89"));
        let kept = json!({"step": "route", "route": "cpu", "state": "kept"});
        assert_eq!(at_step(&scene.run(&defaults(), None).told, "route")?, kept);
    }
    Ok(())
}

#[test]
fn a_gpu_that_is_asked_for_and_runs_no_model_is_refused_with_the_reason_and_nothing_is_changed() -> Tested {
    let scene = Scene::begin()?;
    let said = format!("no GPU of this machine runs the models: {NO_GPU}: give --device cpu");
    assert_eq!(scene.run(&on(Hardware::Gpu), None).ready, Err(Fault::Refused(said)));
    assert_eq!((scene.counter.dials.get(), scene.counter.home.folder.try_exists()?), (0, false));
    Ok(())
}

#[test]
fn a_route_that_was_set_and_is_not_offered_here_gives_way_to_one_that_is_and_setup_says_so() -> Tested {
    let scene = with(SMALL)?;
    scene.counter.home.write(&Config { route: Some(ModelRoute::TensorRt), ..Config::default() })?;
    let seen = scene.run(&defaults(), None);
    let why = "tensorrt was set, and sift does not offer it for this machine: rtx runs instead";
    let told = json!({"step": "route", "route": "rtx", "state": "set", "why": why});
    assert_eq!((seen.ready, at_step(&seen.told, "route")?), (Ok(true), told));
    assert_eq!(scene.counter.home.read()?.route, Some(ModelRoute::Rtx));
    let again = at_step(&scene.run(&defaults(), None).told, "route")?;
    assert_eq!(again, json!({"step": "route", "route": "rtx", "state": "kept"}));
    Ok(())
}

#[test]
fn a_check_names_the_libraries_and_the_route_and_brings_nothing() -> Tested {
    let scene = with(LARGE)?;
    let seen = scene.run(&checking(on(Hardware::Gpu)), None);
    let wanted = [json!(["libraries", "wanted"]), json!(["libraries", "wanted"]), json!(["route", "wanted"])];
    assert_eq!(states(&seen.told)?.get(1..4), Some(wanted.as_slice()));
    let libraries = json!({"step": "libraries", "route": "cpu", "bytes": 11, "disk": 11, "state": "wanted"});
    assert_eq!(at_step(&seen.told, "libraries")?, libraries);
    assert_eq!((seen.ready, scene.counter.dials.get()), (Ok(false), 0));
    assert!(!scene.counter.home.folder.try_exists()?);
    Ok(())
}

fn cut_short(depot: &Depot, asked: &Download<'_>) -> Result<Arrival, Unreached> {
    let Arrival { answered, body } = served(depot, asked)?;
    let cut = asked.length == 10;
    Ok(Arrival { answered, body: if cut { Box::new(io::Read::take(body, 4)) } else { body } })
}

#[test]
fn a_fetch_that_was_cut_short_leaves_the_route_as_it_was_and_the_call_it_names_ends_it() -> Tested {
    let mut scene = Scene { serving: cut_short, ..with(LARGE)? };
    let seen = scene.run(&on(Hardware::Gpu), None);
    let cut = seen.told.lines().find(|line| line.contains("\"route\":\"tensorrt\"")).unwrap_or_default();
    assert!(cut.contains("the connection ended after 4 of 10 bytes of `engine.bin`"), "{cut}");
    assert_eq!(at_step(&seen.told, "route")?, json!({"step": "route", "route": "cpu", "state": "kept"}));
    let missing = json!(["the libraries of tensorrt"]);
    let ended = json!({"step": "ready", "ready": false, "missing": missing, "next": "sift setup --device gpu"});
    assert_eq!((seen.ready, last(&seen.told)?), (Ok(false), ended));
    assert_eq!(scene.counter.home.read()?.route, None);
    scene.serving = served;
    let whole = scene.run(&on(Hardware::Gpu), None);
    assert_eq!((whole.ready, scene.counter.home.read()?.route), (Ok(true), Some(ModelRoute::TensorRt)));
    assert_eq!(fs::read_to_string(only(&scene, ModelRoute::TensorRt)?.join("engine.bin"))?, "the engine");
    Ok(())
}

#[test]
fn a_route_that_is_set_and_whose_libraries_fail_is_named_by_the_plain_call() -> Tested {
    let mut scene = with(LARGE)?;
    scene.counter.home.write(&Config { route: Some(ModelRoute::Rtx), ..Config::default() })?;
    scene.serving = |_, _| Ok(Arrival { answered: Served::Refused(503), body: Box::new(io::empty()) });
    let seen = scene.run(&SetupArguments::default(), None);
    let missing = json!(["ONNX Runtime", "the libraries of rtx", "tiny-offered"]);
    let ended = json!({"step": "ready", "ready": false, "missing": missing, "next": "sift setup"});
    assert_eq!((seen.ready, last(&seen.told)?), (Ok(false), ended));
    assert_eq!(at_step(&seen.told, "route")?, json!({"step": "route", "route": "rtx", "state": "kept"}));
    Ok(())
}

#[test]
fn libraries_that_are_here_are_kept_and_altered_ones_are_brought_anew_on_request() -> Tested {
    let mut scene = with(SMALL)?;
    scene.run(&on(Hardware::Gpu), None);
    let dials = scene.counter.dials.get();
    let library = only(&scene, ModelRoute::Rtx)?.join("provider.bin");
    fs::write(&library, "the PROVIDER")?;
    let kept = scene.run(&SetupArguments::default(), None);
    assert_eq!((kept.ready, scene.counter.dials.get()), (Ok(true), dials));
    let brought = scene.run(&verifying(SetupArguments::default()), None);
    let told = [json!(["libraries", "kept"]), json!(["libraries", "brought"])];
    assert_eq!(states(&brought.told)?.get(1..3), Some(told.as_slice()));
    assert_eq!((fs::read_to_string(&library)?.as_str(), scene.counter.dials.get()), ("the provider", dials + 1));
    scene.gpu = Err(Fault::Failed(NO_GPU.to_owned()));
    let lying = scene.run(&SetupArguments::default(), None);
    assert_eq!((lying.ready, scene.counter.dials.get()), (Ok(true), dials + 1));
    fs::remove_dir_all(library.parent().ok_or("a folder")?)?;
    let lost = scene.run(&SetupArguments::default(), None);
    let why = format!("its libraries do not lie in this home, and sift has none to bring: {NO_GPU}");
    let wanted = json!({"step": "route", "route": "rtx", "state": "kept", "why": why});
    assert_eq!(at_step(&lost.told, "route")?, wanted);
    Ok(())
}

#[test]
fn a_runtime_that_the_settings_name_is_used_and_none_is_brought() -> Tested {
    let scene = Scene::begin()?;
    let library = Some(scene.place("onnxruntime.dll"));
    scene.counter.home.write(&Config { runtime: library.clone(), ..Config::default() })?;
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready, scene.counter.home.read()?), (Ok(true), Config { runtime: library, ..scene.whole() }));
    assert_eq!(scene.brought(ModelRoute::Cpu)?, Vec::<PathBuf>::new());
    Ok(())
}

#[test]
fn a_change_of_the_route_keeps_the_libraries_of_the_other_and_sweeps_an_older_folder_no_engine_holds() -> Tested {
    let mut scene = with(SMALL)?;
    let older = scene.counter.home.folder.join(RUNTIMES).join(format!("rtx-{}", "1".repeat(64)));
    fs::create_dir_all(&older)?;
    fs::write(scene.counter.home.folder.join("sift.toml"), "")?;
    let held = Lock::hold(&scene.counter.home.folder)?;
    scene.run(&on(Hardware::Gpu), None);
    assert!(older.try_exists()?);
    drop(held);
    scene.gpu = Ok(gpu(LARGE, "sm89"));
    scene.counter.home.write(&scene.whole())?;
    assert_eq!(scene.run(&on(Hardware::Gpu), None).ready, Ok(true));
    let count = |route| scene.brought(route).map(|folders| folders.len());
    let counts = [count(ModelRoute::Cpu)?, count(ModelRoute::Rtx)?, count(ModelRoute::TensorRt)?];
    assert_eq!((counts, older.try_exists()?), ([1, 1, 1], false));
    let dials = scene.counter.dials.get();
    for device in [Hardware::Cpu, Hardware::Gpu] {
        assert_eq!((scene.run(&on(device), None).ready, scene.counter.dials.get()), (Ok(true), dials));
    }
    assert_eq!(scene.counter.home.read()?.route, Some(ModelRoute::TensorRt));
    Ok(())
}

#[test]
fn a_folder_of_an_older_sift_that_an_engine_held_is_swept_by_a_later_setup_that_brings_nothing() -> Tested {
    let scene = with(SMALL)?;
    scene.run(&on(Hardware::Gpu), None);
    let runtimes = scene.counter.home.folder.join(RUNTIMES);
    let (older, own) = (runtimes.join(format!("rtx-{}", "1".repeat(64))), runtimes.join("notes"));
    for folder in [&older, &own] {
        fs::create_dir_all(folder)?;
    }
    let lies = || Ok::<_, std::io::Error>([older.try_exists()?, own.try_exists()?]);
    let held = Lock::hold(&scene.counter.home.folder)?;
    assert_eq!((scene.run(&on(Hardware::Gpu), None).ready, lies()?), (Ok(true), [true, true]));
    drop(held);
    scene.run(&checking(on(Hardware::Gpu)), None);
    assert_eq!(lies()?, [true, true]);
    let dials = scene.counter.dials.get();
    let seen = scene.run(&on(Hardware::Gpu), None);
    assert_eq!((seen.ready, scene.counter.dials.get(), lies()?), (Ok(true), dials, [false, true]));
    assert_eq!((scene.brought(ModelRoute::Cpu)?.len(), scene.brought(ModelRoute::Rtx)?.len()), (1, 1));
    Ok(())
}

#[test]
fn libraries_that_were_brought_are_used_also_where_an_older_folder_cannot_be_erased() -> Tested {
    let scene = with(SMALL)?;
    fs::create_dir_all(scene.counter.home.folder.join("LOCK"))?;
    let seen = scene.run(&on(Hardware::Gpu), Some("\n"));
    let libraries = at_step(&seen.told, "libraries")?;
    let why = at(&libraries, "/why").as_str().unwrap_or_default().to_owned();
    assert!(why.starts_with("an older folder of libraries could not be erased: "), "{why}");
    assert!(seen.said.contains(&format!("\n  {why}\n")), "{}", seen.said);
    assert_eq!((at(&libraries, "/state"), seen.ready), (json!("brought"), Ok(true)));
    assert_eq!(scene.counter.home.read()?.route, Some(ModelRoute::Rtx));
    Ok(())
}

#[test]
fn a_model_that_runs_on_a_slower_route_than_the_one_set_is_told_with_the_reason_and_not_called_ready() -> Tested {
    let mut scene = with(SMALL)?;
    scene.loading = |_| {
        let note = Some("Harbour RTX could not load it: the library is damaged".to_owned());
        let model = ModelStatus::Ready { device: "the processor".to_owned(), note };
        Ok(Reply::Loaded(Models { model, ranker: ModelStatus::Unset }))
    };
    let seen = scene.run(&on(Hardware::Gpu), Some("\n"));
    let why = "Harbour RTX could not load it: the library is damaged";
    let start = json!({"step": "start", "package": "tiny-offered", "device": "the processor", "state": "done",
        "elapsed_ms": 0, "why": why});
    assert_eq!(at_step(&seen.told, "start")?, start);
    assert_eq!(last(&seen.told)?, json!({"step": "ready", "ready": false, "missing": ["rtx"], "next": null}));
    let advice = "  tiny-offered runs on the processor: Harbour RTX could not load it: the library is damaged\n\n\
                  5 of 5  sift is not whole yet\n  It is set to rtx and runs on the processor, as the line above says why. Mend \
                  that and run `sift setup --verify` again, or stay with what runs: `sift setup --device cpu`\n";
    assert!(seen.said.ends_with(advice), "{}", seen.said);
    let verified = scene.run(&verifying(on(Hardware::Gpu)), Some("\n"));
    let verifying = "run `sift setup --verify` again, or stay with what runs: `sift setup --device cpu --verify`\n";
    assert!(verified.said.ends_with(verifying), "{}", verified.said);
    Ok(())
}

#[test]
fn a_route_that_was_set_while_a_fetch_was_cut_short_is_the_one_that_is_told() -> Tested {
    let older = |home: &Home| {
        change(home, |config| {
            config.route = Some(ModelRoute::Rtx);
            Ok(())
        })
    };
    let scene = Scene { serving: cut_short, meanwhile: older, ..with(LARGE)? };
    let seen = scene.run(&on(Hardware::Gpu), None);
    assert_eq!(at_step(&seen.told, "route")?, json!({"step": "route", "route": "rtx", "state": "kept"}));
    Ok(())
}

#[test]
fn a_route_that_was_set_while_setup_downloaded_stays_set() -> Tested {
    let processor = |home: &Home| {
        change(home, |config| {
            config.route = Some(ModelRoute::Cpu);
            Ok(())
        })
    };
    let kept = json!({"step": "route", "route": "cpu", "state": "kept"});
    for before in [None, Some(ModelRoute::Rtx)] {
        let scene = Scene { meanwhile: processor, ..with(SMALL)? };
        scene.counter.home.write(&Config { route: before, ..Config::default() })?;
        let seen = scene.run(&on(Hardware::Gpu), None);
        assert_eq!(scene.counter.home.read()?.route, Some(ModelRoute::Cpu), "{before:?}");
        assert_eq!(at_step(&seen.told, "route")?, kept, "{before:?}");
    }
    Ok(())
}

use std::error::Error;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};
use sift_cli::arguments::Hardware;
use sift_cli::engines::{EngineAsked, EngineMaker as _, InstalledMaker};
use sift_core::time::{Clock, Deadline};
use sift_engine::config::{Config, ModelChoice};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{ModelStatus, PROCESSOR_WORD};
use sift_model::libraries::ModelRoute;
use sift_model::offered::ModelKind;
use sift_model::package::Trust;
use sift_model::reading_folder::ReadingFolder;
use sift_model::supplied::folders;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_testkit::programs::standing_in;
use sift_testkit::reading_models::lay_stubs;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::rig::{Tested, at, worker};
use crate::scene::{HERE, Installed, Loading, Scene, Seen, at_step, beside_a_reader, defaults, engine_in, last, on};
use crate::stationed::{AGENT, at_agent, away};
use crate::wheels::gpu;

const ELSEWHERE: &str = "harbour-rtx-3060-10.16.1";
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

fn on_a_card() -> Result<Scene, Box<dyn Error>> {
    Ok(Scene { gpu: Ok(gpu(24, "sm89")), ..beside_a_reader()? })
}

fn parts(scene: &Scene) -> Result<Vec<PathBuf>, Box<dyn Error>> {
    let ModelChoice::Package(folder) = scene.counter.home.read()?.reader else { return Err("a reader".into()) };
    Ok(scene.counter.parts.iter().map(|depot| folder.join(depot.entry().hash)).collect())
}

fn engines(seen: &Seen) -> Result<Vec<Value>, serde_json::Error> {
    let lines = seen.told.lines().filter(|line| line.contains("\"step\":\"engines\""));
    lines.map(serde_json::from_str).collect()
}

fn told(package: &str, state: &str) -> Value {
    json!({"step": "engines", "package": package, "state": state})
}

#[test]
fn every_model_that_is_set_gets_the_engines_it_lacks_for_this_gpu_one_after_the_other_and_in_view() -> Tested {
    let scene = on_a_card()?;
    let seen = scene.run(&defaults(), Some("\n\n"));
    let parts = parts(&scene)?;
    let wanted: Vec<PathBuf> = std::iter::once(scene.counter.resting_place()).chain(parts).collect();
    assert_eq!((seen.ready.clone(), scene.built.take()), (Ok(true), wanted), "{}", seen.said);
    let done = |package| json!({"step": "engines", "package": package, "state": "done", "elapsed_ms": 0});
    assert_eq!(engines(&seen)?, [done("tiny-offered"), done("ocr-1")]);
    let built = |kind: &str, of: &str| {
        format!("  Building the engine of the {kind} package of {of} for Harbour RTX\n  built in 1 s\n")
    };
    let shown = [
        "4 of 5  Preparing the models for this GPU\n".to_owned(),
        built("embedding", "tiny-offered"),
        built("reading", "ocr-1"),
        built("layout", "ocr-1"),
        built("lines", "ocr-1"),
        built("describing", "ocr-1"),
    ];
    assert!(seen.said.contains(&shown.concat()), "{}", seen.said);
    let again = scene.run(&defaults(), None);
    assert_eq!(
        (again.ready.clone(), engines(&again)?),
        (Ok(true), vec![told("tiny-offered", "kept"), told("ocr-1", "kept")])
    );
    assert_eq!((scene.built.take(), again.said), (Vec::new(), String::new()));
    Ok(())
}

#[test]
fn an_engine_of_another_gpu_or_one_left_half_built_does_not_count_and_one_that_is_there_is_not_built_anew() -> Tested {
    let scene = Scene { builder: || Err(Fault::Refused("no builder".to_owned())), ..on_a_card()? };
    scene.run(&defaults(), None);
    let parts = parts(&scene)?;
    let [reading, layout, lines, describing] = parts.as_slice() else { return Err("four parts".into()) };
    engine_in(&scene.counter.resting_place(), HERE)?;
    engine_in(layout, HERE)?;
    engine_in(describing, HERE)?;
    engine_in(reading, ELSEWHERE)?;
    let half = lines.join("engines").join(HERE).join("8x4096");
    fs::create_dir_all(&half)?;
    fs::write(half.join("engine.plan"), "half")?;
    let scene = Scene { builder: || Ok(PathBuf::from("trtexec")), ..scene };
    let seen = scene.run(&defaults(), None);
    assert_eq!((seen.ready.clone(), scene.built.take()), (Ok(true), vec![reading.clone(), lines.clone()]));
    assert_eq!(engines(&seen)?.first(), Some(&told("tiny-offered", "kept")));
    Ok(())
}

fn no_layout(asked: &EngineAsked<'_>) -> Result<(), Fault> {
    let layout = asked.package.join("cpu").join("layout.onnx").is_file();
    if layout {
        return Err(Fault::Failed("the builder `trtexec` failed with exit code 7".to_owned()));
    }
    engine_in(asked.package, HERE).map_err(Fault::failed)
}

#[test]
fn a_build_that_fails_names_its_package_and_what_was_said_and_the_next_setup_goes_on_from_there() -> Tested {
    let mut scene = Scene { building: no_layout, ..on_a_card()? };
    let seen = scene.run(&defaults(), Some("\n\n"));
    let parts = parts(&scene)?;
    let failed = engines(&seen)?.pop().ok_or("the reader's engines")?;
    let layout = parts.get(1).ok_or("the layout")?;
    let said = format!("the engine of the layout package {} was not built: ", layout.display());
    let why =
        at(&failed, "/why").as_str().unwrap_or_default().replace("USUAL", &scene.counter.home.folder.to_string_lossy());
    assert_eq!(
        (at(&failed, "/state"), why),
        (json!("failed"), format!("{said}the builder `trtexec` failed with exit code 7"))
    );
    let ended = json!({"step": "ready", "ready": false, "missing": ["the engines of ocr-1"], "next": null});
    assert_eq!((seen.ready.clone(), last(&seen.told)?), (Ok(false), ended));
    let advice = "  The GPU lacks the engines of ocr-1, as the lines above say why, and until they are built the processor \
                  runs what needs them. Mend that and run `sift setup` again, or stay with the processor: `sift setup \
                  --device cpu`\n";
    assert!(seen.said.ends_with(advice), "{}", seen.said);
    assert!(seen.said.contains("\n  ocr-1 runs on no engine of the GPU: the engine of the layout"), "{}", seen.said);
    assert_eq!(scene.built.take().len(), 3);
    scene.building = |asked| engine_in(asked.package, HERE).map_err(Fault::failed);
    let again = scene.run(&defaults(), None);
    assert_eq!((again.ready, scene.built.take().first()), (Ok(true), Some(layout)));
    Ok(())
}

#[test]
fn without_a_builder_each_model_that_lacks_an_engine_is_told_with_the_reason_and_stays_set() -> Tested {
    let scene = Scene { builder: || Err(Fault::Refused("there is no builder".to_owned())), ..on_a_card()? };
    let seen = scene.run(&defaults(), None);
    let set = scene.counter.home.read()?;
    assert_eq!(set.route, Some(ModelRoute::TensorRt));
    let failed = |why: &str| {
        ["tiny-offered", "ocr-1"]
            .map(|package| json!({"step": "engines", "package": package, "state": "failed", "why": why}))
    };
    assert_eq!((engines(&seen)?, scene.built.take()), (failed("there is no builder").to_vec(), Vec::new()));
    let missing = json!(["the engines of tiny-offered", "the engines of ocr-1"]);
    assert_eq!((seen.ready, at(&last(&seen.told)?, "/missing")), (Ok(false), missing));
    Ok(())
}

#[test]
fn a_model_that_runs_on_the_processor_for_want_of_an_engine_is_not_to_be_read_whole_again() -> Tested {
    let on_the_processor: Loading = |_patience| {
        Ok(away(ModelStatus::Ready { device: PROCESSOR_WORD.to_owned(), note: Some("no engine fits".to_owned()) }))
    };
    let builder = || Err(Fault::Refused("there is no builder".to_owned()));
    let seen = Scene { builder, loading: on_the_processor, ..on_a_card()? }.run(&defaults(), Some("\n\n"));
    let missing = json!(["the engines of tiny-offered", "the engines of ocr-1", "tensorrt"]);
    assert_eq!((seen.ready, at(&last(&seen.told)?, "/missing")), (Ok(false), missing));
    let advice = "Mend that and run `sift setup` again, or stay with the processor: `sift setup --device cpu`\n";
    assert!(seen.said.ends_with(advice), "{}", seen.said);
    Ok(())
}

#[test]
fn while_the_gpu_does_not_answer_no_engine_is_built_and_the_line_says_why_it_is_not_known_whether_one_lacks() -> Tested
{
    let scene = on_a_card()?;
    scene.run(&defaults(), None);
    scene.built.take();
    let scene = Scene { gpu: Err(Fault::Failed("the driver is silent".to_owned())), ..scene };
    let seen = scene.run(&defaults(), Some("\n\n"));
    let why = "whether an engine for the GPU is lacking could not be looked up: the driver is silent";
    let kept = |package| json!({"step": "engines", "package": package, "state": "kept", "why": why});
    assert_eq!((seen.ready.clone(), engines(&seen)?), (Ok(true), vec![kept("tiny-offered"), kept("ocr-1")]));
    assert!(seen.said.contains(&format!("\n  ocr-1: {why}\n")), "{}", seen.said);
    assert_eq!(scene.built.take(), Vec::<PathBuf>::new());
    Ok(())
}

#[test]
fn no_engine_is_built_on_another_route_nor_for_an_agent_on_another_machine() -> Tested {
    let scene = Scene { builder: || Err(Fault::Refused("no builder".to_owned())), ..on_a_card()? };
    for flags in [on(Hardware::Cpu), at_agent(AGENT)] {
        let seen = scene.run(&flags, None);
        assert_eq!((seen.ready.clone(), engines(&seen)?), (Ok(true), Vec::new()), "{}", seen.told);
    }
    assert_eq!(scene.built.take(), Vec::<PathBuf>::new());
    Ok(())
}

#[test]
fn a_card_too_small_for_tensorrt_takes_the_rtx_route_and_gets_no_engine() -> Tested {
    let scene = Scene { gpu: Ok(gpu(8, "sm89")), ..beside_a_reader()? };
    let seen = scene.run(&defaults(), None);
    assert_eq!(at(&at_step(&seen.told, "route")?, "/route"), json!("rtx"));
    assert_eq!((engines(&seen)?, scene.built.take()), (Vec::new(), Vec::new()));
    Ok(())
}

#[test]
fn a_model_that_ranks_gets_the_engine_it_lacks_and_is_named_as_what_it_is() -> Tested {
    let scene = Scene { gpu: Ok(gpu(24, "sm89")), ..Scene::offering(TinyModel::Ranker, ModelKind::Ranking)? };
    let seen = scene.run(&defaults(), Some("\n\n"));
    assert_eq!((seen.ready.clone(), scene.built.take()), (Ok(true), vec![scene.counter.resting_place()]));
    let done = json!({"step": "engines", "package": "tiny-offered", "state": "done", "elapsed_ms": 0});
    assert_eq!(engines(&seen)?, [done]);
    let shown = "\n  Building the engine of the ranking package of tiny-offered for Harbour RTX\n  built in 1 s\n";
    assert!(seen.said.contains(shown), "{}", seen.said);
    Ok(())
}

fn with_its_own_model(worker: PathBuf) -> Result<Scene, Box<dyn Error>> {
    let mut scene = Scene { gpu: Ok(gpu(24, "sm89")), ..Scene::begin()? };
    let own = packaged(&scene.place("own"), TinyModel::Qwen3)?;
    let searched = scene.place("searched");
    fs::create_dir_all(&searched)?;
    scene.installed = Some(Installed { searched, worker, clock: Arc::new(SystemClock::default()) });
    let (ranker, reader) = (ModelChoice::Without, ModelChoice::Without);
    scene.counter.home.write(&Config { model: ModelChoice::Package(own), ranker, reader, ..Config::default() })?;
    Ok(scene)
}

fn put_on_the_search_path(scene: &Scene) -> Result<(), Box<dyn Error>> {
    fs::copy(worker()?, scene.place("searched").join(format!("trtexec{}", std::env::consts::EXE_SUFFIX)))?;
    Ok(())
}

#[test]
fn setup_finds_the_builder_on_the_search_path_and_has_the_worker_program_build_the_engine() -> Tested {
    let place = tempfile::tempdir()?;
    let scene = with_its_own_model(standing_in(place.path(), "worker", "the folder of the engine", 0)?)?;
    put_on_the_search_path(&scene)?;
    let seen = scene.run(&defaults(), None);
    let told = at_step(&seen.told, "engines")?;
    assert_eq!((seen.ready, at(&told, "/state"), at(&told, "/why")), (Ok(true), json!("done"), Value::Null));
    Ok(())
}

#[test]
fn what_the_worker_program_says_of_a_build_that_failed_reaches_the_line_of_setup() -> Tested {
    let scene = with_its_own_model(worker()?)?;
    put_on_the_search_path(&scene)?;
    let seen = scene.run(&defaults(), None);
    let told = at_step(&seen.told, "engines")?;
    let ModelChoice::Package(own) = scene.counter.home.read()?.model else { return Err("a model".into()) };
    let package = Path::new("PLACE").join("own").join(own.file_name().ok_or("a package")?);
    let builder = Path::new("PLACE").join("searched").join(format!("trtexec{}", std::env::consts::EXE_SUFFIX));
    let why = format!(
        "the engine of the embedding package {} was not built: the builder `{}` failed with exit code 2",
        package.display(),
        builder.display()
    );
    assert_eq!((at(&told, "/state"), at(&told, "/why")), (json!("failed"), json!(why)));
    assert_eq!(seen.ready, Ok(false));
    Ok(())
}

#[test]
fn without_a_builder_on_the_search_path_setup_says_where_to_put_it() -> Tested {
    let scene = with_its_own_model(worker()?)?;
    let seen = scene.run(&defaults(), None);
    let told = at_step(&seen.told, "engines")?;
    let why = "a GPU runs a model by TensorRT on engines that its own builder makes from it, and none is here: put the \
               folder that holds the program `trtexec` of TensorRT on the search path";
    assert_eq!((at(&told, "/state"), at(&told, "/why")), (json!("failed"), json!(why)));
    assert_eq!(seen.ready, Ok(false));
    Ok(())
}

#[test]
fn a_model_that_is_forgone_or_cannot_be_used_gets_no_engine() -> Tested {
    let scene = on_a_card()?;
    let gone = ModelChoice::Package(scene.place("gone"));
    let set = Config { model: ModelChoice::Without, reader: gone, ..Config::default() };
    scene.counter.home.write(&set)?;
    let seen = scene.run(&defaults(), None);
    assert_eq!((engines(&seen)?, scene.built.take()), (Vec::new(), Vec::new()));
    Ok(())
}

#[test]
fn the_builder_is_the_one_beside_the_libraries_or_the_first_on_the_search_path() -> Tested {
    let place = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let home = Home::new(place.path(), Arc::new(Disk::from(Arc::clone(&clock))), clock);
    let program = format!("trtexec{}", std::env::consts::EXE_SUFFIX);
    let searched = ["one", "two"].map(|name| place.path().join(name));
    let named = std::env::join_paths(&searched)?;
    let maker = InstalledMaker { home: &home, searched: named, worker: PathBuf::new(), clock: home.clock.as_ref() };
    let none = maker.builder().err().ok_or("a refusal")?.to_string();
    assert!(none.ends_with("put the folder that holds the program `trtexec` of TensorRT on the search path"), "{none}");
    let lay = |folder: &Path| {
        fs::create_dir_all(folder)?;
        fs::write(folder.join(&program), "a program")
    };
    let [_, second] = &searched;
    lay(second)?;
    assert_eq!(maker.builder(), Ok(second.join(&program)));
    let supplied = folders(ModelRoute::TensorRt).into_iter().next().ok_or("a folder of libraries")?;
    let beside = place.path().join("runtimes").join(supplied);
    lay(&beside)?;
    assert_eq!(maker.builder(), Ok(beside.join(&program)));
    Ok(())
}

#[test]
fn what_the_builder_says_reaches_the_caller_through_the_worker_program() -> Tested {
    let place = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Arc::new(Disk::from(Arc::clone(&clock)));
    lay_stubs(files.as_ref(), place.path(), "one")?;
    let deadline = Deadline::within(clock.as_ref(), PATIENCE);
    let model = ReadingFolder::open(files.as_ref(), place.path(), Trust::Name, deadline)?;
    let builder = standing_in(place.path(), "builder", "no memory is left", 7)?;
    let asked = EngineAsked { package: model.layout(), builder: &builder };
    let home = Home::new(place.path(), files, Arc::clone(&clock));
    let run_by = |worker| InstalledMaker { home: &home, searched: OsString::new(), worker, clock: clock.as_ref() };
    let failed = run_by(worker()?).build(&asked).err().ok_or("a failure")?.to_string();
    assert!(failed.contains("failed with exit code 7") && failed.contains("no memory is left"), "{failed}");
    let built = standing_in(place.path(), "worker", "the folder of the engine", 0)?;
    assert_eq!(run_by(built).build(&asked), Ok(()));
    let absent = run_by(place.path().join("no-program")).build(&asked);
    assert!(matches!(absent, Err(Fault::Failed(_))), "{absent:?}");
    Ok(())
}

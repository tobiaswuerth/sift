use std::fs;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::Clock;
use sift_encode::Running;
use sift_engine::access::Granted;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Engine, Options, call_with};
use sift_engine::home::RUNTIMES;
use sift_engine::model::{Anew, ModelSlot, Start, Stationed};
use sift_engine::reply::{ModelStatus, Models, Reply};
use sift_engine::routes::{WorkerFolders, worker_folders};
use sift_engine::starter::threaded;
use sift_model::libraries::ModelRoute;
use sift_model::supplied::{folders, supplied as listed};
use sift_testkit::clock::Still;
use sift_testkit::lingering::{Leaving, Lingering};

use crate::rig::{
    PATIENCE, Rig, Tested, Unplugged, abandoned, answered, options, runtime_folder, searching, status, sync,
    worker_program,
};

#[cfg(windows)]
const PROVIDER: &str = "onnxruntime_providers_nv_tensorrt_rtx.dll";
#[cfg(unix)]
const PROVIDER: &str = "libonnxruntime_providers_nv_tensorrt_rtx.so";

pub(crate) fn set(route: ModelRoute) -> Result<Rig, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("a.md", "amber cedar"), ("b.md", "delta ember")])?;
    rig.add("notes", &folder)?;
    let _front = rig.model()?;
    let runtime = runtime_folder()?;
    rig.configure(|config| {
        config.runtime = Some(runtime);
        config.route = Some(route);
    })?;
    Ok(rig)
}

fn supplied(rig: &Rig) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let name = folders(ModelRoute::Rtx).into_iter().next().ok_or("a folder for the route")?;
    let folder = rig.home.folder.join(RUNTIMES).join(name);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(PROVIDER), b"no library")?;
    Ok(folder)
}

fn started(rig: &Rig) -> Result<Arc<Engine>, Box<dyn std::error::Error>> {
    let chosen = Options { program: worker_program()?, ..options() };
    Ok(Arc::new(Engine::open(rig.home.clone(), chosen, Arc::new(Unplugged))?))
}

fn loaded(engine: &Engine) -> Result<ModelStatus, Box<dyn std::error::Error>> {
    let reply = engine.call(&Call::Load(PATIENCE))?;
    let Reply::Loaded(Models { model, .. }) = reply else { return Err(format!("no models: {reply:?}").into()) };
    Ok(model)
}

fn stepped(status: &ModelStatus) -> Result<String, Box<dyn std::error::Error>> {
    let ModelStatus::Ready { device, note: Some(note) } = status else {
        return Err(format!("no model that runs by a step down: {status:?}").into());
    };
    assert_eq!(device, "cpu");
    Ok(note.clone())
}

#[test]
fn a_route_that_does_not_load_gives_way_and_load_status_sync_and_the_first_answer_say_why() -> Tested {
    let rig = set(ModelRoute::Rtx)?;
    let engine = started(&rig)?;
    let note = stepped(&loaded(&engine)?)?;
    assert!(note.starts_with("set to rtx, runs on cpu: the runtime library "), "{note}");
    assert!(note.contains(PROVIDER) && note.contains("it is not there: `sift setup` brings"), "{note}");
    assert_eq!(stepped(&status(&engine)?.model)?, note);
    assert_eq!(rig.home.read()?.route, Some(ModelRoute::Rtx));
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.fault.as_deref(), one.encoded, one.note.as_deref()), (None, 2, Some(note.as_str())));
    let search = searching(&["amber"], &[], 1000);
    let told = [answered(&engine, &search)?.partial, answered(&engine, &search)?.partial];
    assert_eq!(told, [Some(format!("the model is {note}")), None]);
    abandoned(engine);
    Ok(())
}

#[test]
fn a_slower_route_is_tried_only_where_its_libraries_lie_and_its_own_reason_is_told_too() -> Tested {
    let rig = set(ModelRoute::TensorRt)?;
    let engine = started(&rig)?;
    let absent = stepped(&loaded(&engine)?)?;
    assert!(absent.starts_with("set to tensorrt, runs on cpu: ") && !absent.contains("; rtx: "), "{absent}");
    let folder = supplied(&rig)?;
    let tried = stepped(&loaded(&engine)?)?;
    let (first, second) = tried.split_once("; rtx: ").ok_or_else(|| format!("both reasons: {tried}"))?;
    assert_eq!(first, absent);
    assert!(second.contains(&folder.join(PROVIDER).display().to_string()), "{second}");
    abandoned(engine);
    Ok(())
}

#[test]
fn a_model_that_runs_on_the_route_it_is_set_to_has_nothing_to_tell() -> Tested {
    let rig = set(ModelRoute::Cpu)?;
    let engine = started(&rig)?;
    assert_eq!(loaded(&engine)?, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.encoded, one.note.clone())), Some((2, None)));
    assert_eq!(answered(&engine, &searching(&["amber"], &[], 1000))?.partial, None);
    abandoned(engine);
    Ok(())
}

#[test]
fn a_model_takes_no_more_threads_than_the_settings_say_and_a_changed_number_starts_it_anew() -> Tested {
    let rig = set(ModelRoute::Cpu)?;
    rig.configure(|config| config.threads = NonZeroU32::new(1))?;
    let engine = started(&rig)?;
    let limited = ModelStatus::Ready { device: "cpu (threads: 1)".to_owned(), note: None };
    assert_eq!(loaded(&engine)?, limited);
    rig.configure(|config| config.threads = None)?;
    assert_eq!(loaded(&engine)?, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    abandoned(engine);
    Ok(())
}

#[test]
fn a_runtime_that_the_settings_name_runs_a_model_in_place_of_the_one_that_setup_brought() -> Tested {
    let rig = set(ModelRoute::Cpu)?;
    let name = folders(ModelRoute::Cpu).into_iter().next().ok_or("a folder for the runtime")?;
    let brought = rig.home.folder.join(RUNTIMES).join(name);
    fs::create_dir_all(&brought)?;
    let library = sift_testkit::runtime::library().ok_or("a runtime")?;
    fs::write(brought.join(library.file_name().ok_or("a name")?), b"no library")?;
    let engine = started(&rig)?;
    assert_eq!(loaded(&engine)?, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    abandoned(engine);
    Ok(())
}

#[test]
fn the_runtime_that_setup_brought_runs_a_model_where_the_settings_name_none() -> Tested {
    let rig = set(ModelRoute::Cpu)?;
    rig.configure(|config| config.runtime = None)?;
    let table = listed(ModelRoute::Cpu).ok_or("a table for the processor")?;
    let main = table.needed("").iter().map(|needed| needed.library.name).find(|name| !name.contains('/'));
    let name = folders(ModelRoute::Cpu).into_iter().next().ok_or("a folder for the processor")?;
    let (folder, main) = (rig.home.folder.join(RUNTIMES).join(name), main.ok_or("the runtime's own library")?);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(main), b"no library")?;
    let engine = started(&rig)?;
    let ModelStatus::Failed(why) = loaded(&engine)? else { return Err("a failure".into()) };
    assert!(why.contains(&folder.join(main).display().to_string()), "{why}");
    fs::copy(sift_testkit::runtime::library().ok_or("a runtime")?, folder.join(main))?;
    assert_eq!(loaded(&engine)?, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    abandoned(engine);
    Ok(())
}

#[test]
fn where_no_route_runs_the_reason_of_each_is_told() -> Tested {
    let rig = set(ModelRoute::Rtx)?;
    let bare = rig.dir.path().join("no-runtime");
    fs::create_dir(&bare)?;
    rig.configure(|config| config.runtime = Some(bare.clone()))?;
    let engine = started(&rig)?;
    let ModelStatus::Failed(why) = loaded(&engine)? else { return Err("a failure".into()) };
    assert!(why.starts_with("the model did not start: set to rtx, runs on no route: the runtime library "), "{why}");
    let (_, cpu) = why.split_once("; cpu: ").ok_or_else(|| format!("the reason of the cpu: {why}"))?;
    assert!(cpu.contains("cannot be loaded"), "{cpu}");
    abandoned(engine);
    Ok(())
}

struct Notes {
    slot: Arc<ModelSlot<dyn Running>>,
    left: Arc<Mutex<Vec<Option<String>>>>,
}

fn noted(notes: &[Option<&str>]) -> Notes {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let left = Arc::new(Mutex::new(notes.iter().rev().map(|note| note.map(str::to_owned)).collect::<Vec<_>>()));
    let (leaving, taking) = (Arc::new(Leaving::default()), Arc::clone(&left));
    leaving.allow();
    let start: Start<dyn Running> = Arc::new(move || {
        let note = locked(&taking).pop().flatten();
        Ok(Stationed { model: Arc::new(Lingering::new(&leaving)), note })
    });
    Notes { slot: ModelSlot::new(start, clock, threaded()), left }
}

#[test]
fn a_model_that_stepped_down_is_started_anew_when_it_is_asked_for_and_nobody_uses_it() -> Tested {
    let Notes { slot, left } = noted(&[Some("set to rtx, runs on cpu"), None]);
    let running = slot.awaited(PATIENCE).ok_or("a model in time")??;
    let note = || slot.status().note().map(str::to_owned);
    slot.renew(Anew::Stepped);
    assert_eq!((note().as_deref(), locked(&left).len()), (Some("set to rtx, runs on cpu"), 1));
    drop(running);
    slot.renew(Anew::Failed);
    assert_eq!((note().as_deref(), locked(&left).len()), (Some("set to rtx, runs on cpu"), 1));
    slot.renew(Anew::Stepped);
    drop(slot.awaited(PATIENCE).ok_or("a model in time")??);
    assert_eq!((note(), locked(&left).len()), (None, 0));
    slot.renew(Anew::Stepped);
    assert_eq!(slot.awaited(Duration::ZERO).map(|again| again.is_ok()), Some(true));
    Ok(())
}

#[test]
fn a_step_down_is_news_once_after_each_start() -> Tested {
    let Notes { slot, .. } = noted(&[Some("first"), Some("second")]);
    assert_eq!(slot.news(), None);
    drop(slot.awaited(PATIENCE).ok_or("a model in time")??);
    assert_eq!([slot.news(), slot.news()], [Some("first".to_owned()), None]);
    slot.renew(Anew::Stepped);
    drop(slot.awaited(PATIENCE).ok_or("a model in time")??);
    assert_eq!([slot.news(), slot.news()], [Some("second".to_owned()), None]);
    Ok(())
}

#[test]
fn a_token_holder_is_told_nothing_of_the_route_a_model_runs_on_and_the_owner_still_is() -> Tested {
    let rig = set(ModelRoute::Rtx)?;
    let engine = started(&rig)?;
    let note = stepped(&loaded(&engine)?)?;
    sync(&engine, &[], Wait::Meaning)?;
    let reach = Granted::Scoped { collections: ["notes".to_owned()].into(), sync: false };
    let Reply::Answer(told) = call_with(&engine, &searching(&["amber"], &[], 1000), &reach)? else {
        return Err("a search is answered".into());
    };
    assert_eq!((told.hits.is_empty(), told.partial), (false, None));
    let own = answered(&engine, &searching(&["amber"], &[], 1000))?;
    assert_eq!(own.partial, Some(format!("the model is {note}")));
    abandoned(engine);
    Ok(())
}

#[test]
fn a_worker_is_given_the_runtime_that_is_named_or_supplied_and_the_libraries_supplied_for_its_route() -> Tested {
    let rig = Rig::new()?;
    assert_eq!(worker_folders(&rig.home, ModelRoute::TensorRt)?, WorkerFolders::default());
    let laid = |route: ModelRoute| -> Result<PathBuf, Box<dyn std::error::Error>> {
        let name = folders(route).into_iter().next().ok_or("a folder for the route")?;
        let folder = rig.home.folder.join(RUNTIMES).join(name);
        fs::create_dir_all(&folder)?;
        Ok(folder)
    };
    let (own, libraries) = (laid(ModelRoute::Cpu)?, laid(ModelRoute::TensorRt)?);
    let supplied = WorkerFolders { runtime: Some(own.clone()), libraries: Some(libraries.clone()) };
    assert_eq!(worker_folders(&rig.home, ModelRoute::TensorRt)?, supplied);
    assert_eq!(worker_folders(&rig.home, ModelRoute::Cpu)?.libraries, Some(own));
    let named = PathBuf::from("a-runtime-of-my-own");
    rig.configure(|config| config.runtime = Some(named.clone()))?;
    let beside = WorkerFolders { runtime: Some(named.clone()), libraries: Some(libraries) };
    assert_eq!(worker_folders(&rig.home, ModelRoute::TensorRt)?, beside);
    assert_eq!(worker_folders(&rig.home, ModelRoute::Cpu)?, WorkerFolders { runtime: Some(named), libraries: None });
    Ok(())
}

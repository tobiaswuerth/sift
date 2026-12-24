use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use sift_cli::arguments::Adding;
use sift_cli::settle::{add, remove};
use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_engine::access::{Grant, Rights};
use sift_engine::changes::change;
use sift_engine::config::{Config, Origin};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home, stored_source};
use sift_engine::tokens;
use sift_store::disk::Disk;
use sift_store::lock::Lock;
use sift_testkit::clock::{Still, Together, until};
use tempfile::TempDir;

use crate::rig::{Tested, text};
use crate::scene::published;

const ROUNDS: usize = 12;
const MORE_THAN_PATIENCE: u64 = 300;
const CHANGING: &str = "sift.toml.lock";
const NEXT: &str = "sift sync notes";

struct Shared {
    folder: TempDir,
    home: Home,
}

fn homed(folder: &Path, clock: Arc<dyn Clock>) -> Home {
    Home::new(&folder.join("home"), Arc::new(Disk::from(Arc::clone(&clock))), clock)
}

fn shared() -> Result<Shared, io::Error> {
    let folder = tempfile::tempdir()?;
    for name in ["ours", "theirs"] {
        fs::create_dir(folder.path().join(name))?;
    }
    let home = homed(folder.path(), Arc::new(Still::default()));
    Ok(Shared { folder, home })
}

impl Shared {
    fn place(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn add(&self, name: &str) -> Result<(), Fault> {
        let origin = Origin::Folder(self.place(name));
        change(&self.home, |config| {
            config.collections.insert("notes".to_owned(), origin);
            Ok(())
        })
    }

    fn store(&self, name: &str) -> Tested {
        published(&self.home, "notes", &self.place(name))
    }

    fn stored(&self, name: &str) -> Result<bool, Fault> {
        Ok(stored_source(&self.home, "notes")? == Some(text(&self.place(name))))
    }

    fn adding(&self, name: &str) -> Adding {
        Adding { name: "notes".to_owned(), folder: Some(self.place(name)), ..Adding::default() }
    }
}

#[test]
fn of_two_calls_that_give_one_name_two_folders_at_once_one_is_refused() -> Tested {
    let mut rounds = Vec::new();
    for _ in 0..ROUNDS {
        let shared = shared()?;
        let (barrier, clock) = (Barrier::new(2), Arc::new(Together::of(2)));
        let run = |name: &'static str| {
            let home = homed(shared.folder.path(), Arc::<Together>::clone(&clock));
            barrier.wait();
            let added = add(&home, shared.adding(name), NEXT);
            clock.leave();
            added
        };
        let ended = std::thread::scope(|scope| {
            [scope.spawn(|| run("ours")), scope.spawn(|| run("theirs"))].map(|running| running.join().ok())
        });
        let held = shared.home.read()?.collections.get("notes").and_then(Origin::folder).map(Path::to_path_buf);
        rounds.push(match ended {
            [Some(Ok(_)), Some(Err(Fault::Refused(_)))] => held == Some(shared.place("ours")),
            [Some(Err(Fault::Refused(_))), Some(Ok(_))] => held == Some(shared.place("theirs")),
            _ => false,
        });
    }
    assert_eq!(rounds, [true; ROUNDS]);
    Ok(())
}

#[test]
fn a_collection_waits_for_the_settings_as_long_as_another_works_on_them() -> Tested {
    let shared = shared()?;
    shared.home.write(&Config::default())?;
    let clock = Arc::new(Together::of(2));
    let home = homed(shared.folder.path(), Arc::<Together>::clone(&clock));
    let changing = Lock::file(&shared.home.folder.join(CHANGING))?;
    let added = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| add(&home, shared.adding("ours"), NEXT));
        until(|| waiting.is_finished() || clock.rests() > MORE_THAN_PATIENCE);
        drop(changing);
        clock.leave();
        waiting.join().ok()
    });
    let told: Value = serde_json::from_str(&added.ok_or("a call that ended")??)?;
    let source = text(&shared.place("ours"));
    assert_eq!(told, json!({"added": "notes", "source": source, "dimensions": null, "next": NEXT}));
    Ok(())
}

type Meantime = Box<dyn FnOnce() -> Result<(), Fault> + Send>;

struct Looking {
    still: Still,
    meantime: Mutex<Option<Meantime>>,
    seen: Mutex<Option<Result<(), Fault>>>,
}

impl Looking {
    fn at_first_rest(meantime: Meantime) -> Arc<Self> {
        Arc::new(Self { still: Still::default(), meantime: Mutex::new(Some(meantime)), seen: Mutex::new(None) })
    }
}

impl Clock for Looking {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        let meantime = locked(&self.meantime).take();
        if let Some(meantime) = meantime {
            *locked(&self.seen) = Some(meantime());
        }
        self.still.rest(span);
    }
}

#[test]
fn the_settings_stay_free_while_a_new_collection_waits_for_an_ending_engine_to_leave_the_home() -> Tested {
    let shared = shared()?;
    shared.store("theirs")?;
    let folder = shared.folder.path().to_owned();
    let other = shared.home.clone();
    let looking = Looking::at_first_rest(Box::new(move || change(&other, |_| Ok(()))));
    let clock: Arc<dyn Clock> = Arc::<Looking>::clone(&looking);
    shared.home.write(&Config::default())?;
    let ending = Lock::hold(&shared.home.folder)?;
    let refused = add(&homed(&folder, clock), shared.adding("ours"), NEXT);
    drop(ending);
    let said = "the store of a collection `notes` removed earlier is still held by the running engine: run `sift stop` \
                first, or pick another name";
    assert_eq!((refused, locked(&looking.seen).clone()), (Err(Fault::Refused(said.to_owned())), Some(Ok(()))));
    assert!(shared.stored("theirs")?);
    Ok(())
}

#[test]
fn a_removal_that_broke_off_after_the_settings_is_finished_by_the_next_and_the_one_after_finds_nothing() -> Tested {
    let shared = shared()?;
    shared.store("theirs")?;
    let unknown = Err(Fault::Refused("there is no collection `notes`".to_owned()));
    assert_eq!(remove(&shared.home, "notes", "not yet"), unknown, "the settings are lost");
    assert!(shared.home.store("notes").try_exists()? && shared.home.get(CONFIG)?.is_none());
    shared.home.put(CONFIG, b"")?;
    assert_eq!(remove(&shared.home, "notes", "not yet"), unknown, "the settings are empty");
    shared.add("ours")?;
    let grant = Grant::new(vec!["notes".to_owned()], Rights::default())?;
    tokens::add(&shared.home, "agent", grant)?;
    shared.home.write(&Config::default())?;
    let told: Value = serde_json::from_str(&remove(&shared.home, "notes", "not yet")?)?;
    assert_eq!(told, json!({"removed": "notes", "store_erased": "now"}));
    assert!(!shared.home.store("notes").try_exists()?);
    assert_eq!(tokens::listed(&shared.home)?.len(), 0);
    assert_eq!(remove(&shared.home, "notes", "not yet"), unknown);
    Ok(())
}

#[test]
fn a_removal_that_waited_for_the_home_leaves_the_store_of_a_name_that_was_added_again_meanwhile() -> Tested {
    let shared = shared()?;
    shared.add("ours")?;
    shared.store("theirs")?;
    let ending = Lock::hold(&shared.home.folder)?;
    let (other, theirs) = (shared.home.clone(), Origin::Folder(shared.place("theirs")));
    let looking = Looking::at_first_rest(Box::new(move || {
        change(&other, |config| Ok(config.collections.insert("notes".to_owned(), theirs)))?;
        drop(ending);
        Ok(())
    }));
    let clock: Arc<dyn Clock> = Arc::<Looking>::clone(&looking);
    let told = remove(&homed(shared.folder.path(), clock), "notes", "not yet")?;
    let told: Value = serde_json::from_str(&told)?;
    let kept = "no: the name was added again meanwhile, and its store is in use";
    assert_eq!(told, json!({"removed": "notes", "store_erased": kept}));
    assert_eq!((locked(&looking.seen).clone(), shared.stored("theirs")?), (Some(Ok(())), true));
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Holding {
    Nothing,
    Home,
}

fn left_behind_while_waiting(engine: Holding) -> Result<Result<String, Fault>, Box<dyn std::error::Error>> {
    let shared = shared()?;
    shared.home.write(&Config::default())?;
    let changing = Lock::file(&shared.home.folder.join(CHANGING))?;
    let (folder, holding) = (shared.home.folder.clone(), Arc::new(Mutex::new(None)));
    let kept = Arc::clone(&holding);
    let shared = Arc::new(shared);
    let other = Arc::clone(&shared);
    let looking = Looking::at_first_rest(Box::new(move || {
        other.store("theirs").map_err(Fault::failed)?;
        *locked(&kept) = (engine == Holding::Home).then(|| Lock::hold(&folder)).transpose()?;
        drop(changing);
        Ok(())
    }));
    let clock: Arc<dyn Clock> = Arc::<Looking>::clone(&looking);
    let told = add(&homed(shared.folder.path(), clock), shared.adding("ours"), NEXT);
    assert_eq!((locked(&looking.seen).clone(), shared.stored("theirs")?), (Some(Ok(())), engine == Holding::Home));
    Ok(told)
}

#[test]
fn a_store_left_behind_after_the_look_is_erased_unless_an_engine_holds_it() -> Tested {
    let told: Value = serde_json::from_str(&left_behind_while_waiting(Holding::Nothing)??)?;
    assert_eq!(told.pointer("/added"), Some(&json!("notes")));
    let said = "the store of a collection `notes` removed earlier is still held by the running engine: run `sift stop` \
                first, or pick another name";
    assert_eq!(left_behind_while_waiting(Holding::Home)?, Err(Fault::Refused(said.to_owned())));
    Ok(())
}

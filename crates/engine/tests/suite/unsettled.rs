use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_engine::call::{Call, Wait};
use sift_engine::changes;
use sift_engine::config::Origin;
use sift_engine::engine::{Engine, Options};
use sift_engine::home::{CONFIG, Home};
use sift_engine::reply::{Reply, SyncPhase};
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_store::lock::Lock;
use sift_testkit::clock::{Still, until};

use crate::rig::{Gate, Rig, Tested, Unplugged, gated, listed, options, status, sync, syncing};

type Event = Box<dyn FnOnce() + Send>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Beside {
    BeforeTheRead,
    AfterTheRead,
}

struct Interrupted {
    inner: Disk,
    armed: Arc<Mutex<Option<(Beside, Event)>>>,
}

impl Interrupted {
    fn meet(&self, path: &Path, now: Beside) {
        if path.file_name() != Some(CONFIG.as_ref()) {
            return;
        }
        let mut armed = locked(&self.armed);
        let event = if armed.as_ref().is_some_and(|(when, _)| *when == now) { armed.take() } else { None };
        drop(armed);
        if let Some((_, event)) = event {
            event();
        }
    }
}

impl Space for Interrupted {}

impl Files for Interrupted {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.meet(path, Beside::BeforeTheRead);
        let read = self.inner.read(path, from, length, deadline);
        self.meet(path, Beside::AfterTheRead);
        read
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

struct Running {
    rig: Rig,
    engine: Arc<Engine>,
    armed: Arc<Mutex<Option<(Beside, Event)>>>,
}

fn running(chosen: Options) -> Result<Running, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    rig.add("notes", &rig.folder("notes", &[("a.md", "amber")])?)?;
    let armed: Arc<Mutex<Option<(Beside, Event)>>> = Arc::default();
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let files = Interrupted { inner: Disk::from(Arc::clone(&clock)), armed: Arc::clone(&armed) };
    let home = Home::new(&rig.home.folder, Arc::new(files), clock);
    let engine = Arc::new(Engine::open(home, chosen, Arc::new(Unplugged))?);
    Ok(Running { rig, engine, armed })
}

fn added(home: &Home, name: &str, folder: PathBuf) -> Result<(), sift_engine::fault::Fault> {
    changes::change(home, |config| {
        config.collections.insert(name.to_owned(), Origin::Folder(folder));
        Ok(())
    })
}

impl Running {
    fn names(&self) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        Ok(listed(&self.engine)?.into_iter().map(|one| one.name).collect())
    }

    fn held(&self) -> bool {
        matches!(Lock::hold(&self.rig.home.store("notes")), Err(Failure::Owned(_)))
    }

    fn written(&self, text: &str) -> Tested {
        Ok(fs::write(self.rig.home.folder.join(CONFIG), text)?)
    }

    fn settings(&self) -> Result<String, Box<dyn std::error::Error>> {
        Ok(fs::read_to_string(self.rig.home.folder.join(CONFIG))?)
    }
}

#[test]
fn settings_that_change_while_a_call_reads_them_are_taken_whole_and_as_they_are_now() -> Tested {
    for when in [Beside::BeforeTheRead, Beside::AfterTheRead] {
        let running = running(options())?;
        assert_eq!(running.names()?, ["notes"]);
        let mail = running.rig.folder("mail", &[("b.md", "beryl")])?;
        let (home, engine) = (running.rig.home.clone(), Arc::clone(&running.engine));
        let met = Arc::new(OnceLock::new());
        let noted = Arc::clone(&met);
        let event = move || {
            let added = added(&home, "mail", mail);
            let beside = engine.call(&Call::Collections);
            assert_eq!(noted.set((added, beside)), Ok(()), "it happens once");
        };
        *locked(&running.armed) = Some((when, Box::new(event)));
        assert_eq!(running.names()?, ["mail", "notes"]);
        let (added, beside) = met.get().ok_or("the settings changed beside the call")?;
        assert_eq!(*added, Ok(()));
        let Ok(Reply::Collections(beside)) = beside else { return Err(format!("{beside:?}").into()) };
        assert_eq!(beside.iter().map(|one| one.name.as_str()).collect::<Vec<_>>(), ["mail", "notes"]);
    }
    Ok(())
}

#[test]
fn a_running_engine_keeps_what_it_holds_while_its_settings_cannot_be_read() -> Tested {
    let running = running(options())?;
    sync(&running.engine, &[], Wait::Words)?;
    let settings = running.settings()?;
    let cut = settings.get(..settings.len().saturating_sub(3)).ok_or("most of the settings")?;
    for (how, text) in [("cut", cut), ("emptied", ""), ("blank", " \n"), ("garbled", "[collections\n")] {
        running.written(text)?;
        let refused = running.engine.call(&Call::Collections).err().map(|fault| fault.to_string());
        let shown = status(&running.engine)?;
        assert!(refused.is_some() && refused == shown.config, "{how}: {refused:?}");
        let names = shown.collections.iter().map(|one| one.described.name.as_str()).collect::<Vec<_>>();
        assert_eq!((names, shown.held.len(), running.held()), (vec!["notes"], 0, true), "{how}");
    }
    running.written(&settings)?;
    assert_eq!((running.names()?, running.held()), (vec!["notes".to_owned()], true));
    fs::remove_file(running.rig.home.folder.join(CONFIG))?;
    let missing = status(&running.engine)?;
    assert!(missing.config.is_some_and(|fault| fault.contains("is missing")) && missing.collections.len() == 1);
    Ok(())
}

#[test]
fn settings_without_a_collection_say_so_in_the_file_and_are_no_fault() -> Tested {
    let running = running(options())?;
    running.rig.configure(|config| config.collections.clear())?;
    assert_eq!(status(&running.engine)?.config, None);
    let emptied = running.settings()?;
    assert!(emptied.starts_with("# sift's settings."), "{emptied}");
    running.rig.add("mail", &running.rig.folder("mail", &[("b.md", "beryl")])?)?;
    let settings = running.settings()?;
    assert_eq!((settings.matches("# sift's settings.").count(), settings.starts_with('#')), (1, true), "{settings}");
    assert_eq!(running.names()?, ["mail"]);
    let fresh = Rig::new()?;
    fs::create_dir_all(&fresh.home.folder)?;
    fs::write(fresh.home.folder.join(CONFIG), "\n")?;
    assert_eq!(status(&fresh.engine()?)?.config, None, "nothing was lost where no store lies");
    Ok(())
}

#[test]
fn a_collection_added_again_while_its_sync_still_runs_goes_on_with_the_store_that_sync_writes() -> Tested {
    let gate = Gate::closed();
    let mut chosen = options();
    chosen.starter = gated("sift-sync", Arc::clone(&gate));
    let running = running(chosen)?;
    running.engine.call(&syncing(&["notes"], Wait::Nothing))?;
    running.rig.configure(|config| config.collections.clear())?;
    assert_eq!(running.names()?, Vec::<String>::new());
    assert!(running.held(), "the sync still writes the store");
    running.rig.add("notes", &running.rig.dir.path().join("data").join("notes"))?;
    assert_eq!(running.names()?, ["notes"]);
    gate.open();
    until(|| listed(&running.engine).is_ok_and(|all| all.iter().all(|one| one.syncing.is_none())));
    let all = listed(&running.engine)?;
    let shown = all.iter().map(|one| (one.name.as_str(), one.documents, one.fault.clone())).collect::<Vec<_>>();
    assert_eq!(shown, [("notes", 1, None)]);
    let again = sync(&running.engine, &["notes"], Wait::Words)?;
    let again = again.first().ok_or("one sync")?;
    assert_eq!((again.phase, again.unchanged, again.fault.clone()), (SyncPhase::Done, 1, None));
    Ok(())
}

#[test]
fn a_removed_collection_lets_go_of_its_store_once_its_sync_has_ended() -> Tested {
    let gate = Gate::closed();
    let mut chosen = options();
    chosen.starter = gated("sift-sync", Arc::clone(&gate));
    let running = running(chosen)?;
    running.engine.call(&syncing(&["notes"], Wait::Nothing))?;
    running.rig.configure(|config| config.collections.clear())?;
    assert_eq!((running.names()?.len(), running.held()), (0, true));
    gate.open();
    until(|| !running.held());
    assert_eq!(status(&running.engine)?.held.len(), 1);
    Ok(())
}

#[test]
fn whatever_lies_among_the_stores_is_listed_and_costs_the_status_nothing_else() -> Tested {
    let running = running(options())?;
    sync(&running.engine, &[], Wait::Words)?;
    let stores = running.rig.home.store("notes").parent().ok_or("the stores")?.to_path_buf();
    fs::write(stores.join("desktop.ini"), "[ViewState]")?;
    fs::create_dir_all(stores.join("notes - Copy"))?;
    fs::create_dir_all(stores.join("older"))?;
    fs::write(stores.join("older").join("MANIFEST-1"), "no manifest of this format")?;
    let shown = status(&running.engine)?;
    assert_eq!(shown.collections.len(), 1);
    let held: Vec<&str> = shown.held.iter().map(|one| one.name.as_str()).collect();
    assert_eq!(held, ["desktop.ini", "notes - Copy", "older"]);
    assert!(shown.held.iter().all(|one| one.fault.as_ref().is_some_and(|fault| fault.contains("no collection"))));
    Ok(())
}

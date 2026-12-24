use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_engine::call::{Call, Wait};
use sift_engine::changes;
use sift_engine::config::{Origin, Remote, Secret};
use sift_engine::engine::{Engine, Options};
use sift_engine::fault::Fault;
use sift_engine::home::{CONFIG, Home};
use sift_engine::reply::{Reply, SyncPhase};
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_store::lock::Lock;
use sift_testkit::clock::{Still, until};

use crate::fakes::Scripted;
use crate::remote::remote;
use crate::rig::{Gate, Rig, Tested, Unplugged, gated, listed, options, status, sync, syncing};

type Event = Box<dyn FnOnce() + Send>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Beside {
    BeforeTheRead,
    AfterTheRead,
}

struct Interrupted {
    inner: Disk,
    away: Arc<AtomicBool>,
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
        if self.away.load(Ordering::SeqCst) { Err(Failure::Missing(path.to_owned())) } else { self.inner.length(path) }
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
        if self.away.load(Ordering::SeqCst) { Ok(Vec::new()) } else { self.inner.list(folder) }
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }
}

struct Running {
    rig: Rig,
    engine: Arc<Engine>,
    armed: Arc<Mutex<Option<(Beside, Event)>>>,
    away: Arc<AtomicBool>,
}

fn running(chosen: Options) -> Result<Running, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    rig.add("notes", &rig.folder("notes", &[("a.md", "amber")])?)?;
    let armed: Arc<Mutex<Option<(Beside, Event)>>> = Arc::default();
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let away = Arc::new(AtomicBool::new(false));
    let files =
        Interrupted { inner: Disk::from(Arc::clone(&clock)), away: Arc::clone(&away), armed: Arc::clone(&armed) };
    let home = Home::new(&rig.home.folder, Arc::new(files), clock);
    let engine = Arc::new(Engine::open(home, chosen, Arc::new(Unplugged))?);
    Ok(Running { rig, engine, armed, away })
}

fn added(home: &Home, name: &str, folder: PathBuf) -> Result<(), sift_engine::fault::Fault> {
    changes::change(home, |config| {
        config.collections.insert(name.to_owned(), Origin::Folder(folder));
        Ok(())
    })
}

fn exchanged(home: &Home, old: &str, new: &str, folder: PathBuf) -> Result<(), Fault> {
    changes::change(home, |config| {
        config.collections.remove(old);
        config.collections.insert(new.to_owned(), Origin::Folder(folder));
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
    let held: Vec<String> = status(&running.engine)?.held.into_iter().filter_map(|one| one.fault).collect();
    assert_eq!((held.len(), held.concat().matches(", or delete the folder ").count()), (1, 1), "{held:?}");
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

#[test]
fn a_running_engine_keeps_what_it_holds_though_its_settings_are_gone_and_a_foreign_file_lies_beside() -> Tested {
    let running = running(options())?;
    sync(&running.engine, &[], Wait::Words)?;
    let settings = running.settings()?;
    fs::write(running.rig.home.folder.join(".sift.toml.swp"), "an editor's own")?;
    fs::remove_file(running.rig.home.folder.join(CONFIG))?;
    let shown = status(&running.engine)?;
    let lost = shown.config.ok_or("a fault")?;
    assert_eq!((shown.collections.len(), lost.contains("sift.toml: is missing: "), running.held()), (1, true, true));
    let opened = Engine::open(running.rig.home.clone(), options(), Arc::new(Unplugged)).err();
    assert!(opened.is_none_or(|fault| !fault.to_string().contains("it is no sift 4 home")));
    running.written(&settings)?;
    assert_eq!((running.names()?, status(&running.engine)?.config), (vec!["notes".to_owned()], None));
    Ok(())
}

fn overlapping(fault: &str) -> bool {
    fault.contains("overlaps sift's own folder")
}

enum Away {
    Removed,
    At(Origin),
    AroundTheHome,
}

#[test]
fn a_collection_that_is_away_while_its_sync_runs_comes_back_to_its_store_and_its_folder_is_not_to_be_deleted() -> Tested
{
    let remote = Remote {
        address: "far.example.org:7000".to_owned(),
        token: Secret::new("a-token"),
        collection: "notes".to_owned(),
        certificate: None,
    };
    for (away, advised) in [(Away::Removed, 1), (Away::At(Origin::Remote(remote)), 0), (Away::AroundTheHome, 0)] {
        let gate = Gate::closed();
        let mut chosen = options();
        chosen.starter = gated("sift-sync", Arc::clone(&gate));
        let running = running(chosen)?;
        let (around, home) = (matches!(away, Away::AroundTheHome), running.rig.dir.path().to_path_buf());
        running.engine.call(&syncing(&["notes"], Wait::Nothing))?;
        running.rig.configure(|config| {
            config.collections.clear();
            let origin = match away {
                Away::Removed => return,
                Away::At(origin) => origin,
                Away::AroundTheHome => Origin::Folder(home),
            };
            config.collections.insert("notes".to_owned(), origin);
        })?;
        let told: Vec<String> = status(&running.engine)?.held.into_iter().filter_map(|one| one.fault).collect();
        assert_eq!(told.len(), advised, "{told:?}");
        let refused = listed(&running.engine)?.iter().filter_map(|one| one.fault.as_deref()).any(overlapping);
        assert_eq!(refused, around, "a folder around the home is refused");
        assert!(told.iter().all(|fault| !fault.contains("delete the folder")), "{told:?}");
        running.rig.configure(|config| config.tuning.model_idle = Duration::from_mins(7))?;
        assert!(running.held(), "the sync still writes the store");
        running.rig.add("notes", &running.rig.dir.path().join("data").join("notes"))?;
        let back = listed(&running.engine)?;
        assert_eq!(back.iter().map(|one| one.fault.clone()).collect::<Vec<_>>(), [None]);
        gate.open();
        until(|| listed(&running.engine).is_ok_and(|all| all.iter().all(|one| one.syncing.is_none())));
    }
    Ok(())
}

#[test]
fn a_collection_whose_folder_holds_sifts_own_home_is_shown_with_the_reason_and_never_read() -> Tested {
    let running = running(options())?;
    let around = running.rig.dir.path().to_path_buf();
    running.rig.add("all", &around)?;
    let all = listed(&running.engine)?;
    let fault = all.iter().find(|one| one.name == "all").and_then(|one| one.fault.clone()).ok_or("a reason")?;
    assert!(fault.contains("overlaps sift's own folder"), "{fault}");
    let told = sync(&running.engine, &["all"], Wait::Words)?;
    assert!(told.iter().all(|one| one.fault.is_some() && one.added == 0), "{told:?}");
    Ok(())
}

#[test]
fn a_collection_whose_folder_cannot_be_looked_at_is_served_from_its_store() -> Tested {
    let running = running(options())?;
    sync(&running.engine, &[], Wait::Words)?;
    let moved = running.rig.dir.path().join("a|b");
    running.rig.configure(|config| drop(config.collections.insert("notes".to_owned(), Origin::Folder(moved))))?;
    let all = listed(&running.engine)?;
    assert_eq!(all.iter().map(|one| (one.documents, one.fault.clone())).collect::<Vec<_>>(), [(1, None)]);
    Ok(())
}

#[test]
fn a_collection_added_or_removed_while_a_status_is_gathered_has_its_store_not_offered_for_deletion() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("mail", &[("b.md", "beryl")])?;
    rig.add("notes", &rig.folder("notes", &[("a.md", "amber")])?)?;
    let met: Arc<OnceLock<Weak<Engine>>> = Arc::default();
    let (known, home) = (Arc::clone(&met), rig.home.clone());
    let far = Scripted::new(move |_, _| {
        let engine = known.get().and_then(Weak::upgrade);
        let synced = engine
            .filter(|_| exchanged(&home, "notes", "mail", folder.clone()).is_ok())
            .map(|engine| engine.call(&syncing(&["mail"], Wait::Words)).is_ok());
        Err(Fault::Unreachable(format!("synced beside it: {synced:?}")))
    });
    rig.configure(|config| drop(config.collections.insert("team".to_owned(), Origin::Remote(remote()))))?;
    let engine = Arc::new(rig.engine_with(far)?);
    sync(&engine, &["notes"], Wait::Words)?;
    assert_eq!(met.set(Arc::downgrade(&engine)).ok(), Some(()));
    let shown = status(&engine)?;
    let beside = shown.remote.iter().filter_map(|one| one.fault.clone()).collect::<Vec<_>>();
    assert_eq!((beside, shown.held), (vec!["synced beside it: Some(true)".to_owned()], Vec::new()));
    Ok(())
}

#[test]
fn a_running_engine_whose_whole_home_is_out_of_reach_keeps_what_it_holds() -> Tested {
    let running = running(options())?;
    sync(&running.engine, &[], Wait::Words)?;
    running.away.store(true, Ordering::SeqCst);
    let shown = status(&running.engine)?;
    let lost = shown.config.ok_or("a fault")?;
    assert_eq!((shown.collections.len(), lost.contains("sift.toml: is missing: ")), (1, true), "{lost}");
    running.away.store(false, Ordering::SeqCst);
    assert_eq!((running.names()?, status(&running.engine)?.config), (vec!["notes".to_owned()], None));
    Ok(())
}

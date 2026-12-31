use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_engine::config::{Config, ModelChoice};
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{Described, Documents, Missed, Reply, SyncPhase, Synced};
use sift_search::answer::{Answer, LACKING};
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::Fake;
use sift_testkit::kit::{MFA, VPN};
use sift_testkit::worker::Serving;

use crate::fakes::Scripted;
use crate::rig::{Gate, Rig, Tested, Wait, answered, listed, options, read, searching, settled, status, sync};

#[derive(Default)]
pub(crate) struct Armed {
    pub(crate) removals: AtomicBool,
    pub(crate) refusal: AtomicBool,
    reads: AtomicBool,
    pub(crate) links: AtomicBool,
    pub(crate) gate: OnceLock<Arc<Gate>>,
}

struct Failing {
    inner: Disk,
    armed: Arc<Armed>,
}

impl Space for Failing {}

impl Files for Failing {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        if self.armed.reads.load(Ordering::SeqCst) && path.extension() == Some(OsStr::new("lex")) {
            return Err(Failure::Damaged(path.to_path_buf()));
        }
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        if self.armed.links.load(Ordering::SeqCst) {
            return Err(Failure::Refused { path: to.to_path_buf(), reason: "the disk is full".to_owned() });
        }
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        let published = path.to_string_lossy().contains("stores")
            && path.parent().and_then(Path::file_name) != Some(OsStr::new("tmp"));
        if let Some(gate) = self.armed.gate.get().filter(|_| published) {
            gate.pass();
        }
        let refuses = || self.armed.removals.load(Ordering::SeqCst) || self.armed.refusal.swap(false, Ordering::SeqCst);
        if published && refuses() {
            return Err(Failure::Refused { path: path.to_path_buf(), reason: "the disk refuses".to_owned() });
        }
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

pub(crate) fn failing_engine(rig: &Rig) -> Result<(Engine, Arc<Armed>), Box<dyn std::error::Error>> {
    let armed = Arc::new(Armed::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let files = Failing { inner: Disk::from(Arc::clone(&clock)), armed: Arc::clone(&armed) };
    let home = Home::new(&rig.home.folder, Arc::new(files), clock);
    Ok((Engine::open(home, options(rig), Scripted::new(|_, _| Err(Fault::refused("never"))))?, armed))
}

#[test]
fn a_sync_of_a_folder_that_vanished_reports_the_failure_and_is_done() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    fs::remove_dir_all(&folder)?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(one.phase, SyncPhase::Done);
    assert!(one.fault.as_deref().is_some_and(|fault| fault.contains("notes")), "{one:?}");
    assert!(Reply::Synced(synced).faulted());
    Ok(())
}

fn stored(rig: &Rig) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut held = Vec::new();
    for place in ["", "seg", "catalog", "tmp"] {
        for entry in fs::read_dir(rig.home.store("notes").join(place))? {
            held.push(entry?.path());
        }
    }
    held.sort_unstable();
    Ok(held)
}

#[test]
fn a_sync_that_fails_leaves_the_files_the_store_held_before_and_no_other() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let (engine, armed) = failing_engine(&rig)?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let before = stored(&rig)?;
    fs::write(folder.join("tides.txt"), "The harbour log lists the tides.")?;
    armed.links.store(true, Ordering::SeqCst);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let fault = synced.first().and_then(|one| one.fault.clone()).ok_or("a fault")?;
    assert!(fault.ends_with("the disk is full"), "{fault}");
    assert_eq!(stored(&rig)?, before);
    Ok(())
}

#[test]
fn a_clearing_that_fails_after_a_sync_has_failed_is_told_beside_the_syncs_fault() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let (engine, armed) = failing_engine(&rig)?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    fs::write(folder.join("tides.txt"), "The harbour log lists the tides.")?;
    armed.links.store(true, Ordering::SeqCst);
    armed.removals.store(true, Ordering::SeqCst);
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let detail = status(&engine)?;
    let last = detail.collections.first().and_then(|each| each.last.as_ref()).ok_or("a last sync")?;
    let told = last.fault.as_deref().ok_or("a fault")?;
    assert!(told.contains("the disk is full; clearing: "), "{told}");
    Ok(())
}

#[test]
fn a_sweep_that_fails_after_a_sync_is_noted_on_the_sync_and_its_last_answer() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let (engine, armed) = failing_engine(&rig)?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    fs::write(folder.join("mfa.txt"), "Codes now come from a hardware key.")?;
    armed.removals.store(true, Ordering::SeqCst);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    assert_eq!(synced.len(), 1);
    let detail = status(&engine)?;
    let last = detail.collections.first().and_then(|each| each.last.as_ref()).ok_or("a last sync")?;
    assert!(last.fault.as_deref().is_some_and(|fault| fault.starts_with("merging: ")), "{last:?}");
    Ok(())
}

#[test]
fn a_sweep_that_fails_after_the_model_failed_is_told_beside_the_models_fault() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let gone = rig.home.folder.join("no-model");
    rig.home.write(&Config { model: ModelChoice::Package(gone), ..rig.home.read()? })?;
    let (engine, armed) = failing_engine(&rig)?;
    let before = sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let fault = before.first().and_then(|one| one.fault.clone()).ok_or("the model's fault")?;
    assert!(!fault.contains("merging: "), "{fault}");
    fs::write(folder.join("mfa.txt"), "Codes now come from a hardware key.")?;
    armed.removals.store(true, Ordering::SeqCst);
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let detail = status(&engine)?;
    let last = detail.collections.first().and_then(|each| each.last.as_ref()).ok_or("a last sync")?;
    let told = last.fault.as_deref().ok_or("a fault")?;
    assert!(told.starts_with(&format!("{fault}; merging: ")), "{told}");
    Ok(())
}

#[test]
fn a_file_of_the_home_that_cannot_be_removed_says_why() -> Tested {
    let rig = Rig::new()?;
    let armed = Arc::new(Armed::default());
    armed.removals.store(true, Ordering::SeqCst);
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let files = Failing { inner: Disk::from(Arc::clone(&clock)), armed };
    let home = Home::new(&rig.home.folder, Arc::new(files), clock);
    let path = rig.home.store("notes").join("segment");
    home.files.write(&path, b"x")?;
    let fault = home.remove("stores/notes/segment").err().ok_or("a fault")?;
    assert!(matches!(&fault, Fault::Refused(reason) if reason.contains("the disk refuses")), "{fault:?}");
    Ok(())
}

#[test]
fn a_failed_sync_names_its_collection_is_done_and_carries_the_reason() {
    let failed = Synced::failed("notes", "the disk refuses");
    assert_eq!(failed.name, "notes");
    assert_eq!(failed.phase, SyncPhase::Done);
    assert_eq!(failed.fault.as_deref(), Some("the disk refuses"));
    assert_eq!(failed.failed.len(), 0);
    assert_eq!(failed.elapsed_ms, 0);
}

#[test]
fn only_a_failed_read_or_a_failed_sync_counts_as_faulted() {
    let quiet = [
        Reply::Answer(Answer::default()),
        Reply::Collections(vec![Described::default()]),
        Reply::Stopping { note: None },
        Reply::Documents(Documents::default()),
        Reply::Synced(vec![Synced::default()]),
    ];
    assert!(quiet.iter().all(|reply| !reply.faulted()));
    let missed = Documents {
        failed: vec![Missed { pointer: "a/b".to_owned(), reason: "no".to_owned() }],
        ..Documents::default()
    };
    assert!(Reply::Documents(missed).faulted());
    let counted_only = Synced { failures: 3, ..Synced::default() };
    assert!(Reply::Synced(vec![counted_only]).faulted(), "a sync afar counts its failures and names none");
}

#[test]
fn a_model_that_has_encoded_nothing_yet_says_to_sync_when_a_search_wants_meaning() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let refusing = Serving::start("tok", Fake::new("m"))?;
    rig.serve(&format!("another@{}", refusing.address))?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let found = answered(&engine, &searching(&["wireguard"], &[], 4_000))?;
    assert_eq!(found.partial.as_deref(), Some("meaning was left out: no passage is encoded yet: sync to encode them"));
    assert_eq!(listed(&engine)?.len(), 1);
    Ok(())
}

#[test]
fn a_store_whose_index_cannot_be_read_is_still_listed_from_its_summaries() -> Tested {
    let rig = Rig::new()?;
    let text = format!("---\nkind: note\n---\n{VPN}");
    let folder = rig.folder("notes", &[("vpn.md", &text), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let (engine, armed) = failing_engine(&rig)?;
    sync(&engine, &[], Wait::Words)?;
    rig.clock.advance(Duration::from_secs(1));
    until(|| engine.idle() > Duration::ZERO);
    armed.reads.store(true, Ordering::SeqCst);
    let all = listed(&engine)?;
    let one = all.first().ok_or("a collection")?;
    let names: Vec<&str> = one.fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(one.fault, None);
    assert_eq!(names, ["kind"]);
    Ok(())
}

#[test]
fn a_store_with_a_damaged_segment_is_listed_with_what_it_lacks_until_a_sync_heals_it() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let whole = answered(&engine, &searching(&["wireguard"], &[], 4000))?.hits.len();
    assert_eq!(whole, 1);
    settled(&engine);
    drop(engine);
    let store = rig.home.store("notes");
    let held = fs::read_dir(store.join("seg"))?.filter_map(Result::ok).map(|entry| entry.file_name());
    let mut texts = held.filter(|name| Path::new(name).extension() == Some(OsStr::new("text")));
    let name = texts.find_map(|name| name.into_string().ok()).ok_or("a text")?;
    let path = store.join(format!("seg/{name}"));
    let mut bytes = fs::read(&path)?;
    let last = bytes.len().saturating_sub(5);
    let Some(byte) = bytes.get_mut(last) else { return Err("a byte".into()) };
    *byte ^= 0xff;
    fs::write(&path, bytes)?;
    let again = rig.engine()?;
    let lacking = format!("{LACKING}: {}", path.display());
    assert_eq!(listed(&again)?.first().and_then(|each| each.fault.clone()), Some(lacking));
    let answer = answered(&again, &searching(&["wireguard"], &[], 4000))?;
    assert_eq!((answer.hits.len(), answer.partial), (0, Some(format!("notes {LACKING}"))));
    sync(&again, &[], Wait::Words)?;
    settled(&again);
    assert_eq!(listed(&again)?.first().and_then(|each| each.fault.clone()), None);
    let healed = answered(&again, &searching(&["wireguard"], &[], 4000))?;
    assert_eq!((healed.hits.len(), healed.partial), (whole, None));
    Ok(())
}

#[test]
fn a_file_damaged_under_a_running_engine_costs_its_segment_until_a_sync_heals_it() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let store = rig.home.store("notes");
    let held = fs::read_dir(store.join("seg"))?.filter_map(Result::ok).map(|entry| entry.file_name());
    let mut texts = held.filter(|name| Path::new(name).extension() == Some(OsStr::new("text")));
    let name = texts.find_map(|name| name.into_string().ok()).ok_or("a text")?;
    let path = store.join(format!("seg/{name}"));
    let mut bytes = fs::read(&path)?;
    let Some(byte) = bytes.get_mut(30) else { return Err("a byte".into()) };
    *byte ^= 0xff;
    fs::write(&path, bytes)?;
    let lacking = format!("{LACKING}: {}", path.display());
    let answer = answered(&engine, &searching(&["wireguard"], &[], 4000))?;
    assert_eq!((answer.hits.len(), answer.partial), (0, Some(format!("notes {LACKING}"))));
    assert_eq!(listed(&engine)?.first().and_then(|each| each.fault.clone()), Some(lacking));
    let unread = read(&engine, &["notes/vpn.md:1-2"], 4_000)?;
    let reasons: Vec<&str> = unread.failed.iter().map(|missed| missed.reason.as_str()).collect();
    assert_eq!(reasons, [format!("`notes/vpn.md` cannot be read now: its collection {LACKING}")]);
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    assert_eq!(listed(&engine)?.first().and_then(|each| each.fault.clone()), None);
    let healed = answered(&engine, &searching(&["wireguard"], &[], 4000))?;
    assert_eq!((healed.hits.len(), healed.partial), (1, None));
    Ok(())
}

#[test]
fn a_file_found_damaged_by_a_search_is_healed_by_the_first_sync_of_the_next_engine() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN), ("mfa.txt", MFA)])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let seg = rig.home.store("notes").join("seg");
    let held = fs::read_dir(&seg)?.filter_map(Result::ok).map(|entry| entry.path());
    let texts: Vec<_> = held.filter(|path| path.extension() == Some(OsStr::new("text"))).collect();
    for path in texts {
        let mut bytes = fs::read(&path)?;
        *bytes.get_mut(30).ok_or("a byte")? ^= 0xff;
        fs::write(&path, bytes)?;
    }
    let lacking = answered(&engine, &searching(&["wireguard"], &[], 4000))?;
    assert_eq!((lacking.hits.len(), lacking.partial), (0, Some(format!("notes {LACKING}"))));
    settled(&engine);
    engine.close()?;
    drop(engine);
    let next = rig.engine()?;
    sync(&next, &[], Wait::Words)?;
    let healed = answered(&next, &searching(&["wireguard"], &[], 4000))?;
    assert_eq!((healed.hits.len(), healed.partial), (1, None));
    Ok(())
}

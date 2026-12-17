use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};
use sift_core::time::{Clock, Deadline};
use sift_serve::call::Wait;
use sift_serve::engine::Engine;
use sift_serve::home::Home;
use sift_store::disk::{Disk, SystemClock};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::until;

use crate::common::{Site, Tested, folders, listed, opened, search, status, sync};

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy)]
enum Mode {
    Hold,
    Refuse,
}

/// The files of a disk, except that the `nth` word list written is held until released or refused.
struct Gated {
    inner: Disk,
    mode: Mode,
    nth: usize,
    written: AtomicUsize,
    holding: AtomicBool,
    open: Mutex<bool>,
    opened: Condvar,
}

impl Gated {
    fn new(mode: Mode, nth: usize, clock: Arc<dyn Clock>) -> Self {
        let (written, holding) = (AtomicUsize::new(0), AtomicBool::new(false));
        Self { inner: Disk::new(clock), mode, nth, written, holding, open: Mutex::new(false), opened: Condvar::new() }
    }

    fn holding(&self) -> bool {
        self.holding.load(Ordering::SeqCst)
    }

    fn release(&self) {
        *locked(&self.open) = true;
        self.opened.notify_all();
    }

    fn wait(&self) {
        drop(awaited(&self.opened, locked(&self.open), PATIENCE, |open| !*open));
    }
}

impl Files for Gated {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        self.inner.read(path, from, length, deadline)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        if path.to_string_lossy().contains(".lex") && self.written.fetch_add(1, Ordering::SeqCst) + 1 == self.nth {
            match self.mode {
                Mode::Refuse => {
                    return Err(Failure::Refused { path: path.to_owned(), reason: "the disk refused it".to_owned() });
                }
                Mode::Hold => {
                    self.holding.store(true, Ordering::SeqCst);
                    self.wait();
                }
            }
        }
        self.inner.write(path, bytes)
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

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

struct Merging {
    _site: Site,
    gate: Arc<Gated>,
    engine: Arc<Engine>,
}

/// A collection synced, every document of it rewritten and synced again: the second sync leaves a segment of dead
/// rows, which is merged after the sync is answered; the third word list written is the merged one.
fn merging(mode: Mode) -> Result<Merging, Box<dyn std::error::Error>> {
    let site = Site::new()?;
    let notes = site.folder("alpha", &[("a.md", "amber cedar"), ("b.md", "basalt delta")])?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let gate = Arc::new(Gated::new(mode, 3, Arc::clone(&clock)));
    let home = Home::new(&site.dir.path().join("home"), gate.clone(), clock);
    home.write(&folders(&[("alpha", &notes)]))?;
    let engine = opened(&home)?;
    sync(&engine, &[], Wait::Meaning)?;
    fs::write(notes.join("a.md"), "ember fjord garnet")?;
    fs::write(notes.join("b.md"), "harbor island juniper kelp")?;
    sync(&engine, &[], Wait::Meaning)?;
    Ok(Merging { _site: site, gate, engine })
}

fn idle(engine: &Engine) -> bool {
    listed(engine).is_ok_and(|all| all.iter().all(|one| one.syncing.is_none()))
}

#[test]
fn while_segments_are_merged_after_a_sync_the_collection_shows_as_merging_and_still_answers() -> Tested {
    let Merging { gate, engine, _site } = merging(Mode::Hold)?;
    until(|| gate.holding());
    let all = listed(&engine)?;
    assert_eq!(all.first().and_then(|one| one.syncing.as_deref()), Some("merging segments"));
    assert_eq!(search(&engine, &["garnet"], &[], 4_000)?.hits.len(), 1);
    gate.release();
    until(|| idle(&engine));
    assert_eq!(search(&engine, &["garnet"], &[], 4_000)?.hits.len(), 1);
    assert_eq!(search(&engine, &["amber"], &[], 4_000)?.hits.len(), 0);
    Ok(())
}

#[test]
fn a_merge_the_disk_refuses_leaves_the_collection_as_it_was_and_the_job_ends() -> Tested {
    let Merging { engine, _site, .. } = merging(Mode::Refuse)?;
    until(|| idle(&engine));
    assert_eq!(search(&engine, &["garnet"], &[], 4_000)?.hits.len(), 1);
    assert_eq!(search(&engine, &["amber"], &[], 4_000)?.hits.len(), 0);
    let shown = status(&engine)?;
    let last = shown.collections.first().and_then(|detail| detail.last.clone()).ok_or("a last sync")?;
    assert_eq!(last.state, "failed");
    assert!(last.fault.is_some_and(|fault| fault.starts_with("merging: ")));
    Ok(())
}

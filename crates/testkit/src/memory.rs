use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::num::{far, wide};
use sift_core::time::{Clock, Deadline, Moment};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};

use crate::stall::Stall;

struct Trip {
    name: String,
    after: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileUse {
    Read,
    Change,
}

struct Stalling {
    at: FileUse,
    name: String,
    stall: Arc<Stall>,
}

struct Refusing {
    name: String,
    why: Option<Failure>,
}

struct Withholding {
    name: String,
    why: Failure,
}

#[derive(Default)]
struct MemoryState {
    files: BTreeMap<PathBuf, Vec<u8>>,
    settled: BTreeMap<PathBuf, Vec<u8>>,
    changed: BTreeMap<PathBuf, u64>,
    lossy: bool,
    changes: u64,
    crash_at: Option<u64>,
    refuse_at: Option<u64>,
    crashed: bool,
    reads: u64,
    read: u64,
    largest: u64,
    unwinding: Option<Trip>,
    refusing: Option<Refusing>,
    spoiling: Option<Trip>,
    keeping: Option<Withholding>,
    stalling: Vec<Stalling>,
}

impl MemoryState {
    fn place(&mut self, path: &Path, bytes: Vec<u8>) {
        self.files.insert(path.to_owned(), bytes);
        self.changed.insert(path.to_owned(), self.changes);
    }

    fn settle(&mut self, folder: &Path) {
        if let Some(bytes) = self.files.get(folder).cloned() {
            self.settled.insert(folder.to_owned(), bytes);
        }
        self.settled.retain(|path, _| path.parent() != Some(folder));
        let inside = self.files.iter().filter(|(path, _)| path.parent() == Some(folder));
        self.settled.extend(inside.map(|(path, bytes)| (path.clone(), bytes.clone())));
    }

    fn spoils(&mut self, path: &Path) -> bool {
        let named = |trip: &&mut Trip| trip.after > 0 && path.to_string_lossy().contains(trip.name.as_str());
        self.spoiling.as_mut().filter(named).map(|trip| trip.after = trip.after.saturating_sub(1)).is_some()
    }

    fn tripped(&mut self, path: &Path) -> Option<String> {
        let trip = self.unwinding.as_mut().filter(|trip| path.to_string_lossy().contains(trip.name.as_str()))?;
        if trip.after > 0 {
            trip.after = trip.after.saturating_sub(1);
            return None;
        }
        Some(trip.name.clone())
    }
}

pub struct Memory {
    pub faults: Faults,
}

pub fn settle_move(faults: &Faults, from: &Path, to: &Path) {
    let mut state = locked(&faults.state);
    let moved: Vec<PathBuf> = state.settled.keys().filter(|path| path.starts_with(from)).cloned().collect();
    state.settled.retain(|path, _| !path.starts_with(to));
    for path in moved {
        let place = path.strip_prefix(from).map_or_default(|rest| to.join(rest));
        let bytes = state.settled.remove(&path).unwrap_or_default();
        state.settled.insert(place, bytes);
    }
}

#[must_use]
pub fn bytes_read(faults: &Faults) -> u64 {
    locked(&faults.state).read
}

#[must_use]
pub fn largest_write(faults: &Faults) -> u64 {
    locked(&faults.state).largest
}

pub fn date(faults: &Faults, file: &Path, at: Duration) {
    locked(&faults.state).changed.insert(file.to_owned(), Moment::default().after(at).nanos());
}

#[must_use]
pub fn room(faults: &Faults) -> u64 {
    faults.free.load(Ordering::Relaxed)
}

pub fn set_free(faults: &Faults, bytes: u64) {
    faults.free.store(bytes, Ordering::Relaxed);
}

pub fn refuse_a_read(faults: &Faults, name: &str) {
    locked(&faults.state).refusing = Some(Refusing { name: name.to_owned(), why: None });
}

pub fn fail_a_read(faults: &Faults, name: &str, why: Failure) {
    locked(&faults.state).refusing = Some(Refusing { name: name.to_owned(), why: Some(why) });
}

pub fn spoil_openings(faults: &Faults, name: &str, times: u64) {
    locked(&faults.state).spoiling = Some(Trip { name: name.to_owned(), after: times });
}

pub fn refuse_a_removal(faults: &Faults, name: &str, why: Failure) {
    locked(&faults.state).keeping = Some(Withholding { name: name.to_owned(), why });
}

#[must_use]
pub fn stalled_write(faults: &Faults, name: &str) -> Arc<Stall> {
    stalled(faults, FileUse::Change, name)
}

#[must_use]
pub fn stalled_read(faults: &Faults, name: &str) -> Arc<Stall> {
    stalled(faults, FileUse::Read, name)
}

fn stalled(faults: &Faults, at: FileUse, name: &str) -> Arc<Stall> {
    let stall = Arc::new(Stall::default());
    locked(&faults.state).stalling.push(Stalling { at, name: name.to_owned(), stall: Arc::clone(&stall) });
    stall
}

pub struct Faults {
    state: Arc<Mutex<MemoryState>>,
    clock: Arc<dyn Clock>,
    free: AtomicU64,
}

impl From<Arc<dyn Clock>> for Memory {
    fn from(clock: Arc<dyn Clock>) -> Self {
        let faults = Faults { state: Arc::default(), clock, free: AtomicU64::new(u64::MAX) };
        Self { faults }
    }
}

impl Faults {
    pub fn unwind_on_read(&self, name: &str, after: u64) {
        locked(&self.state).unwinding = Some(Trip { name: name.to_owned(), after });
    }

    pub fn crash_at(&self, change: u64) {
        locked(&self.state).crash_at = Some(change);
    }

    pub fn refuse_at(&self, change: u64) {
        locked(&self.state).refuse_at = Some(change);
    }

    #[must_use]
    pub fn changes(&self) -> u64 {
        locked(&self.state).changes
    }

    #[must_use]
    pub fn crashed(&self) -> bool {
        locked(&self.state).crashed
    }

    #[must_use]
    pub fn reads(&self) -> u64 {
        locked(&self.state).reads
    }

    pub fn lose_unsettled_on_restart(&self) {
        locked(&self.state).lossy = true;
    }

    #[must_use]
    pub fn restarted(&self) -> Memory {
        let old = locked(&self.state);
        let files = if old.lossy { old.settled.clone() } else { old.files.clone() };
        let (settled, changed) = (files.clone(), old.changed.clone());
        let fresh = MemoryState { settled, files, changed, lossy: old.lossy, ..MemoryState::default() };
        drop(old);
        let state = Arc::new(Mutex::new(fresh));
        let free = AtomicU64::new(self.free.load(Ordering::Relaxed));
        Memory { faults: Self { state, clock: Arc::clone(&self.clock), free } }
    }

    pub fn damage(&self, path: &Path, at: usize) {
        let mut state = locked(&self.state);
        if let Some(byte) = state.files.get_mut(path).and_then(|bytes| bytes.get_mut(at)) {
            *byte ^= 0x40;
        }
    }

    #[must_use]
    pub fn paths(&self) -> Vec<PathBuf> {
        locked(&self.state).files.keys().cloned().collect()
    }
}

fn alive<'a>(state: &'a Mutex<MemoryState>, path: &Path) -> Result<MutexGuard<'a, MemoryState>, Failure> {
    let state = locked(state);
    if state.crashed { Err(crashed(path)) } else { Ok(state) }
}

fn stall(state: &Mutex<MemoryState>, at: FileUse, path: &Path) {
    let named = |stalling: &Stalling| stalling.at == at && path.to_string_lossy().contains(stalling.name.as_str());
    let mut held = locked(state);
    let Some(first) = held.stalling.iter().position(named) else { return };
    let stalling = held.stalling.remove(first);
    drop(held);
    stalling.stall.hold();
}

fn change<'a>(state: &'a Mutex<MemoryState>, path: &Path) -> Result<MutexGuard<'a, MemoryState>, Failure> {
    stall(state, FileUse::Change, path);
    let mut state = alive(state, path)?;
    if state.crash_at.is_some_and(|at| at <= state.changes) {
        state.crashed = true;
        return Err(crashed(path));
    }
    let number = state.changes;
    state.changes = number.saturating_add(1);
    if state.refuse_at.take_if(|at| *at <= number).is_some() {
        return Err(Failure::Refused { path: path.to_owned(), reason: "the fake files refused this write".to_owned() });
    }
    Ok(state)
}

struct Appended {
    state: Arc<Mutex<MemoryState>>,
    path: PathBuf,
}

impl Draft for Appended {
    fn append(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        let mut state = change(&self.state, &self.path)?;
        state.largest = state.largest.max(wide(bytes.len()));
        state.files.entry(self.path.clone()).or_default().extend_from_slice(bytes);
        let now = state.changes;
        state.changed.insert(self.path.clone(), now);
        Ok(())
    }

    fn seal(self: Box<Self>) -> Result<(), Failure> {
        change(&self.state, &self.path).map(drop)
    }
}

fn crashed(path: &Path) -> Failure {
    Failure::Refused { path: path.to_owned(), reason: "the process crashed".to_owned() }
}

impl Space for Memory {
    fn changed(&self, file: &Path) -> Result<u64, Failure> {
        let state = alive(&self.faults.state, file)?;
        let known = state.files.contains_key(file).then(|| state.changed.get(file).copied().unwrap_or_default());
        known.ok_or_else(|| Failure::Missing(file.to_owned()))
    }
}

impl Files for Memory {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        let state = alive(&self.faults.state, path)?;
        state.files.get(path).map(|bytes| wide(bytes.len())).ok_or_else(|| Failure::Missing(path.to_owned()))
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        stall(&self.faults.state, FileUse::Read, path);
        let mut state = alive(&self.faults.state, path)?;
        if let Some(name) = state.tripped(path) {
            drop(state);
            std::panic::resume_unwind(Box::new(format!("the fake files broke on reading `{name}`")));
        }
        if deadline.passed(self.faults.clock.as_ref()) {
            return Err(Failure::Late(path.to_owned()));
        }
        if let Some(refusal) = state.refusing.take_if(|refusal| path.to_string_lossy().contains(&refusal.name)) {
            let reason = "the fake files refused this read".to_owned();
            return Err(refusal.why.unwrap_or_else(|| Failure::Refused { path: path.to_owned(), reason }));
        }
        state.reads = state.reads.saturating_add(1);
        state.read = state.read.saturating_add(length);
        let spoilt = from == 0 && state.spoils(path);
        let bytes = state.files.get(path).ok_or_else(|| Failure::Missing(path.to_owned()))?;
        let end = far(from.saturating_add(length));
        let mut read =
            bytes.get(far(from)..end).map(<[u8]>::to_vec).ok_or_else(|| Failure::Damaged(path.to_owned()))?;
        read.iter_mut().take(usize::from(spoilt)).for_each(|byte| *byte ^= 1);
        Ok(read)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        let mut state = change(&self.faults.state, path)?;
        if state.files.contains_key(path) {
            return Err(Failure::Exists(path.to_owned()));
        }
        state.place(path, Vec::new());
        Ok(Box::new(Appended { state: Arc::clone(&self.faults.state), path: path.to_owned() }))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        let torn = bytes.get(..bytes.len() / 2).unwrap_or_default().to_vec();
        let mut state = match change(&self.faults.state, path) {
            Ok(state) => state,
            Err(failure) => {
                locked(&self.faults.state).files.entry(path.to_owned()).or_insert(torn);
                return Err(failure);
            }
        };
        if state.files.contains_key(path) {
            return Err(Failure::Exists(path.to_owned()));
        }
        state.largest = state.largest.max(wide(bytes.len()));
        state.place(path, bytes.to_vec());
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        let mut state = change(&self.faults.state, from)?;
        let bytes = state.files.remove(from).ok_or_else(|| Failure::Missing(from.to_owned()))?;
        state.files.insert(to.to_owned(), bytes);
        let changed = state.changed.remove(from).unwrap_or_default();
        state.changed.insert(to.to_owned(), changed);
        Ok(())
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        let mut state = change(&self.faults.state, to)?;
        if state.files.contains_key(to) {
            return Err(Failure::Exists(to.to_owned()));
        }
        let bytes = state.files.get(from).cloned().ok_or_else(|| Failure::Missing(from.to_owned()))?;
        state.files.insert(to.to_owned(), bytes);
        let changed = state.changed.get(from).copied().unwrap_or_default();
        state.changed.insert(to.to_owned(), changed);
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        let mut state = change(&self.faults.state, path)?;
        if let Some(kept) = state.keeping.take_if(|kept| path.to_string_lossy().contains(kept.name.as_str())) {
            return Err(kept.why);
        }
        let before = state.files.len();
        state.files.retain(|held, _| !held.starts_with(path));
        state.changed.retain(|held, _| !held.starts_with(path));
        if state.files.len() < before { Ok(()) } else { Err(Failure::Missing(path.to_owned())) }
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        let state = alive(&self.faults.state, folder)?;
        let below = state.files.keys().filter_map(|path| path.strip_prefix(folder).ok());
        let names: BTreeSet<String> = below
            .filter_map(|rest| rest.components().next())
            .map(|first| first.as_os_str().to_string_lossy().into_owned())
            .collect();
        Ok(names.into_iter().collect())
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        let mut state = change(&self.faults.state, folder)?;
        state.settle(folder);
        Ok(())
    }
}

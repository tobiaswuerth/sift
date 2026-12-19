use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use sift_core::held::locked;
use sift_core::num::{far, wide};
use sift_core::time::{Clock, Deadline};
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files};

struct Trip {
    name: String,
    after: u64,
}

#[derive(Default)]
struct MemoryState {
    files: BTreeMap<PathBuf, Vec<u8>>,
    changes: u64,
    crash_at: Option<u64>,
    crashed: bool,
    reads: u64,
    unwinding: Option<Trip>,
}
impl MemoryState {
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
    state: Arc<Mutex<MemoryState>>,
    clock: Arc<dyn Clock>,
}

impl Memory {
    #[must_use]
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { state: Arc::default(), clock }
    }

    pub fn unwind_on_read(&self, name: &str, after: u64) {
        locked(&self.state).unwinding = Some(Trip { name: name.to_owned(), after });
    }

    pub fn crash_at(&self, change: u64) {
        locked(&self.state).crash_at = Some(change);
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

    #[must_use]
    pub fn restarted(&self) -> Self {
        let files = locked(&self.state).files.clone();
        Self {
            state: Arc::new(Mutex::new(MemoryState { files, ..MemoryState::default() })),
            clock: Arc::clone(&self.clock),
        }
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

    fn alive(&self, path: &Path) -> Result<MutexGuard<'_, MemoryState>, Failure> {
        alive(&self.state, path)
    }

    fn change(&self, path: &Path) -> Result<MutexGuard<'_, MemoryState>, Failure> {
        change(&self.state, path)
    }
}

fn alive<'a>(state: &'a Mutex<MemoryState>, path: &Path) -> Result<MutexGuard<'a, MemoryState>, Failure> {
    let state = locked(state);
    if state.crashed { Err(crashed(path)) } else { Ok(state) }
}

fn change<'a>(state: &'a Mutex<MemoryState>, path: &Path) -> Result<MutexGuard<'a, MemoryState>, Failure> {
    let mut state = alive(state, path)?;
    if state.crash_at == Some(state.changes) {
        state.crashed = true;
        return Err(crashed(path));
    }
    state.changes = state.changes.saturating_add(1);
    Ok(state)
}

struct Appended {
    state: Arc<Mutex<MemoryState>>,
    path: PathBuf,
}

impl Draft for Appended {
    fn append(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        let mut state = change(&self.state, &self.path)?;
        state.files.entry(self.path.clone()).or_default().extend_from_slice(bytes);
        Ok(())
    }

    fn seal(self: Box<Self>) -> Result<(), Failure> {
        change(&self.state, &self.path).map(drop)
    }
}

fn crashed(path: &Path) -> Failure {
    Failure::Refused { path: path.to_owned(), reason: "the process crashed".to_owned() }
}

impl Files for Memory {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        let state = self.alive(path)?;
        state.files.get(path).map(|bytes| wide(bytes.len())).ok_or_else(|| Failure::Missing(path.to_owned()))
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let mut state = self.alive(path)?;
        if let Some(name) = state.tripped(path) {
            drop(state);
            std::panic::resume_unwind(Box::new(format!("the fake files broke on reading `{name}`")));
        }
        if deadline.passed(self.clock.as_ref()) {
            return Err(Failure::Late(path.to_owned()));
        }
        state.reads = state.reads.saturating_add(1);
        let bytes = state.files.get(path).ok_or_else(|| Failure::Missing(path.to_owned()))?;
        let end = far(from.saturating_add(length));
        bytes.get(far(from)..end).map(<[u8]>::to_vec).ok_or_else(|| Failure::Damaged(path.to_owned()))
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        let mut state = self.change(path)?;
        if state.files.contains_key(path) {
            return Err(Failure::Exists(path.to_owned()));
        }
        state.files.insert(path.to_owned(), Vec::new());
        Ok(Box::new(Appended { state: Arc::clone(&self.state), path: path.to_owned() }))
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> Result<(), Failure> {
        let torn = bytes.get(..bytes.len() / 2).unwrap_or_default().to_vec();
        let mut state = match self.change(path) {
            Ok(state) => state,
            Err(failure) => {
                locked(&self.state).files.entry(path.to_owned()).or_insert(torn);
                return Err(failure);
            }
        };
        if state.files.contains_key(path) {
            return Err(Failure::Exists(path.to_owned()));
        }
        state.files.insert(path.to_owned(), bytes.to_vec());
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        let mut state = self.change(from)?;
        let bytes = state.files.remove(from).ok_or_else(|| Failure::Missing(from.to_owned()))?;
        state.files.insert(to.to_owned(), bytes);
        Ok(())
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        let mut state = self.change(to)?;
        if state.files.contains_key(to) {
            return Err(Failure::Exists(to.to_owned()));
        }
        let bytes = state.files.get(from).cloned().ok_or_else(|| Failure::Missing(from.to_owned()))?;
        state.files.insert(to.to_owned(), bytes);
        Ok(())
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        let mut state = self.change(path)?;
        state.files.remove(path).map(|_| ()).ok_or_else(|| Failure::Missing(path.to_owned()))
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        let state = self.alive(folder)?;
        let below = state.files.keys().filter_map(|path| path.strip_prefix(folder).ok());
        let names: BTreeSet<String> = below
            .filter_map(|rest| rest.components().next())
            .map(|first| first.as_os_str().to_string_lossy().into_owned())
            .collect();
        Ok(names.into_iter().collect())
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.change(folder).map(|_| ())
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        let mut state = self.change(folder)?;
        state.files.retain(|path, _| !path.starts_with(folder));
        Ok(())
    }
}

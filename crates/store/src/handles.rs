use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::{Path, PathBuf};

use crate::shards::Shards;

pub const MOST_IDLE: usize = 512;
const RACK_ROOM: usize = 64;

struct Idle<T> {
    handle: T,
    used: u64,
}

struct Rack<T> {
    idle: HashMap<PathBuf, VecDeque<Idle<T>>>,
    count: usize,
    tick: u64,
    closings: u64,
}

impl<T> Default for Rack<T> {
    fn default() -> Self {
        Self { idle: HashMap::new(), count: 0, tick: 0, closings: 0 }
    }
}

impl<T> Rack<T> {
    fn take(&mut self, path: &Path) -> Option<T> {
        let latest = self.idle.get_mut(path)?.pop_back()?;
        self.count = self.count.saturating_sub(1);
        Some(latest.handle)
    }

    fn put(&mut self, path: &Path, handle: T) {
        self.tick = self.tick.saturating_add(1);
        self.idle.entry(path.to_owned()).or_default().push_back(Idle { handle, used: self.tick });
        self.count = self.count.saturating_add(1);
    }

    fn longest_idle(&mut self) -> Option<T> {
        self.idle.retain(|_, alike| !alike.is_empty());
        let longest = self.idle.values_mut().min_by_key(|alike| alike.front().map(|idle| idle.used))?;
        let freed = longest.pop_front()?;
        self.count = self.count.saturating_sub(1);
        Some(freed.handle)
    }

    fn cleared(&mut self, paths: &[&Path]) -> Vec<VecDeque<Idle<T>>> {
        self.closings = self.closings.saturating_add(1);
        let below = |held: &Path| paths.iter().any(|path| held.starts_with(path));
        let freed: Vec<_> = self.idle.extract_if(|held, _| below(held)).map(|(_, alike)| alike).collect();
        self.count = freed.iter().fold(self.count, |count, alike| count.saturating_sub(alike.len()));
        freed
    }
}

pub struct Handles<T> {
    racks: Shards<Rack<T>>,
    room: usize,
}

impl<T> Handles<T> {
    #[must_use]
    pub fn new(most_idle: usize) -> Self {
        let racks = most_idle.div_ceil(RACK_ROOM).max(1);
        Self { racks: Shards::new(racks), room: most_idle.div_euclid(racks) }
    }

    pub fn lent<R>(
        &self,
        path: &Path,
        open: impl FnOnce() -> io::Result<T>,
        mut read: impl FnMut(&mut T) -> io::Result<R>,
    ) -> io::Result<R> {
        let mut rack = self.racks.of(path);
        let (idle, closings) = (rack.take(path), rack.closings);
        drop(rack);
        if let Some(mut handle) = idle {
            let value = read(&mut handle);
            if value.is_ok() {
                self.keep(path, handle, closings);
                return value;
            }
            self.close(&[path]);
        }
        let before = self.racks.of(path).closings;
        let mut handle = open()?;
        let value = read(&mut handle)?;
        self.keep(path, handle, before);
        Ok(value)
    }

    fn keep(&self, path: &Path, handle: T, closings: u64) {
        let mut rack = self.racks.of(path);
        if rack.closings != closings {
            return;
        }
        rack.put(path, handle);
        let freed = if rack.count > self.room { rack.longest_idle() } else { None };
        drop(rack);
        drop(freed);
    }

    pub fn closed<R>(&self, paths: &[&Path], act: impl FnOnce() -> R) -> R {
        self.close(paths);
        let done = act();
        self.close(paths);
        done
    }

    fn close(&self, paths: &[&Path]) {
        let freed: Vec<_> = self.racks.each().map(|mut rack| rack.cleared(paths)).collect();
        drop(freed);
    }
}

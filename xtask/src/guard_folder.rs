use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::grounds::common;
use crate::holds::whole;
use crate::states::{key, there};
use crate::turns::Clock;

pub const GUARD_FOLDER: &str = "sift-guard";
const LOCK: &str = "lock";
const LOCK_PATIENCE: Duration = Duration::from_secs(2);
pub const MOMENT: Duration = Duration::from_millis(50);
pub const BUSY: &str = "another call holds the records of the guard and does not let go";
pub const UNUSABLE: &str = "the guard cannot use this record of its own: if it stays so, delete it";

pub struct GuardFolder {
    pub git: PathBuf,
}

impl GuardFolder {
    pub fn of(root: &Path) -> io::Result<Self> {
        Ok(Self { git: common(root)? })
    }

    #[must_use]
    pub fn stands(&self) -> bool {
        self.git.join(GUARD_FOLDER).is_dir()
    }

    #[must_use]
    pub fn file(&self, name: &str) -> PathBuf {
        self.git.join(GUARD_FOLDER).join(name)
    }

    #[must_use]
    pub fn place(&self, name: &str) -> String {
        format!("{}/{GUARD_FOLDER}/{name}", key(&self.git))
    }

    pub fn read(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        there(fs::read(self.file(name))).map_err(|error| self.unusable(name, &error))
    }

    #[must_use]
    pub fn unusable(&self, name: &str, error: &io::Error) -> io::Error {
        io::Error::new(error.kind(), format!("{}: {UNUSABLE}: {error}", self.place(name)))
    }

    pub fn text(&self, name: &str) -> io::Result<Option<String>> {
        Ok(self.read(name)?.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub fn alone<T>(&self, clock: &dyn Clock, act: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        fs::create_dir_all(self.git.join(GUARD_FOLDER))?;
        let since = clock.now();
        loop {
            if let Some(lock) = whole(&self.file(LOCK))? {
                let done = act();
                drop(lock);
                return done;
            }
            if clock.now().saturating_sub(since) >= LOCK_PATIENCE {
                return Err(io::Error::other(BUSY));
            }
            clock.rest(MOMENT);
        }
    }
}

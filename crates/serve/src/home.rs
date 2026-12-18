use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::text::told;
use sift_core::time::{Clock, Deadline};
use sift_sched::pool::rested;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::lock::Lock;

use crate::json::config::{parsed, printed};

pub const CONFIG: &str = "sift.json";
const DRAFT: &str = ".new";
const STORES: &str = "stores";
const OWN: [&str; 4] = ["LOCK", "door.json", "door.json.new", STORES];
const MOST_NAME: usize = 64;
const PATIENCE: Duration = Duration::from_secs(5);
/// Held while a process reads, changes and writes the configuration, so that no change is lost.
const CHANGING: &str = "sift.json.lock";
const AGAIN: Duration = Duration::from_millis(20);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub address: String,
    pub token: String,
    pub collection: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Folder(PathBuf),
    Remote(Remote),
}

impl Source {
    /// The folder this source indexes, if it is a folder of this machine.
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Self::Folder(folder) => Some(folder),
            Self::Remote(_) => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub model: Option<PathBuf>,
    pub worker: Option<String>,
    pub listen: Option<String>,
    pub token: Option<String>,
    pub collections: BTreeMap<String, Source>,
}

#[derive(Clone)]
pub struct Home {
    pub folder: PathBuf,
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
}

impl Home {
    #[must_use]
    pub fn new(folder: &Path, files: Arc<dyn Files>, clock: Arc<dyn Clock>) -> Self {
        Self { folder: folder.to_owned(), files, clock }
    }

    pub fn read(&self) -> Result<(Config, Vec<u8>), String> {
        let Some(bytes) = self.get(CONFIG)? else {
            let held = self.files.list(&self.folder).map_err(told)?;
            if let Some(foreign) = held.iter().find(|name| !OWN.contains(&name.as_str()) && !name.starts_with(CONFIG)) {
                return Err(format!(
                    "it holds `{foreign}` but no {CONFIG}, so it is no sift 4 home: give an empty or new folder"
                ));
            }
            return Ok((Config::default(), Vec::new()));
        };
        let config = parsed(&bytes).map_err(|fault| format!("{}: {fault}", self.folder.join(CONFIG).display()))?;
        Ok((config, bytes))
    }

    pub fn write(&self, config: &Config) -> Result<(), String> {
        self.put(CONFIG, &printed(config))
    }

    /// Reads the configuration, changes it and writes it back while no other process changes it; waits up to five
    /// seconds for one that does.
    pub fn changing<T>(&self, change: impl FnOnce(&mut Config) -> Result<T, String>) -> Result<T, String> {
        let _held = changeable(&self.folder, self.clock.as_ref())?;
        let (mut config, _) = self.read()?;
        let changed = change(&mut config)?;
        self.write(&config)?;
        Ok(changed)
    }

    pub fn get(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let path = self.folder.join(name);
        let bytes = match self.files.length(&path) {
            Err(Failure::Missing(_)) => return Ok(None),
            length => {
                let deadline = Deadline::within(self.clock.as_ref(), PATIENCE);
                length.and_then(|length| self.files.read(&path, 0, length, deadline))
            }
        };
        bytes.map(Some).map_err(told)
    }

    pub fn put(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let (draft, path) = (self.folder.join(format!("{name}{DRAFT}")), self.folder.join(name));
        let cleared = match self.files.remove(&draft) {
            Ok(()) | Err(Failure::Missing(_)) => Ok(()),
            Err(failure) => Err(failure),
        };
        let written =
            cleared.and_then(|()| self.files.write(&draft, bytes)).and_then(|()| self.files.rename(&draft, &path));
        written.map_err(told)
    }

    pub fn drop_file(&self, name: &str) -> Result<(), String> {
        match self.files.remove(&self.folder.join(name)) {
            Ok(()) | Err(Failure::Missing(_)) => Ok(()),
            Err(failure) => Err(failure.to_string()),
        }
    }

    #[must_use]
    pub fn store(&self, name: &str) -> PathBuf {
        self.folder.join(STORES).join(name)
    }

    pub fn stores(&self) -> Result<Vec<String>, String> {
        self.files.list(&self.folder.join(STORES)).map_err(told)
    }

    pub fn erase(&self, name: &str) -> Result<(), String> {
        named(name)?;
        self.files.erase(&self.store(name)).map_err(told)
    }
}

/// Whether a name is one Windows reserves for a device, which no folder may take.
fn device(name: &str) -> bool {
    let numbered =
        |prefix: &str| name.strip_prefix(prefix).is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']));
    matches!(name, "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
}

pub fn named(name: &str) -> Result<(), String> {
    let letters = name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte));
    let leading = name.bytes().next().is_some_and(|byte| byte.is_ascii_alphanumeric());
    if device(name) {
        return Err(format!("`{name}` names a device on Windows, so no store can be made for it: pick another name"));
    }
    if letters && leading && name.len() <= MOST_NAME {
        Ok(())
    } else {
        Err(format!(
            "`{name}` cannot name a collection: use up to {MOST_NAME} lower-case letters, digits, - and _, starting \
             with a letter or digit"
        ))
    }
}

/// The lock of a configuration change in `folder`, once no other process holds it; waits up to five seconds for one
/// that does.
fn changeable(folder: &Path, clock: &dyn Clock) -> Result<Lock, String> {
    let started = clock.now();
    loop {
        match Lock::file(&folder.join(CHANGING)) {
            Err(Failure::Owned(_)) if clock.now().since(started) < PATIENCE => rested(AGAIN),
            Err(Failure::Owned(_)) => {
                let folder = folder.display();
                return Err(format!("another sift process is changing the configuration in {folder}: try again"));
            }
            held => return held.map_err(told),
        }
    }
}

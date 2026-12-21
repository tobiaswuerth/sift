use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::lock::Lock;
use sift_store::publish::newest;

use crate::config::{Config, check_name};
use crate::fault::Fault;
use crate::json::config::{parsed, printed};
use crate::json::door::FILE as DOOR;

pub const CONFIG: &str = "sift.json";
pub const TOKENS: &str = "tokens.json";
const DRAFT: &str = ".new";
const STORES: &str = "stores";
const HOME_LOCK: &str = "LOCK";
const CHANGING: &str = "sift.json.lock";
const LOCK_PATIENCE: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(20);
const SOURCE_PATIENCE: Duration = Duration::from_secs(5);
const SOURCE_CACHE: u64 = 64 << 10;
const LOST: &str = "restore it from a copy or fix the file, or add each collection again under its old name and \
                    source with `sift add NAME FOLDER`; no store has been erased";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub config: Config,
    pub fault: Option<String>,
}

#[derive(Clone)]
pub struct Home {
    pub folder: PathBuf,
    pub files: Arc<dyn Files>,
    pub clock: Arc<dyn Clock>,
}

pub fn standing(home: &Home) -> Result<Standing, Fault> {
    let Some(bytes) = home.get(CONFIG)? else {
        refuse_foreign(&home.folder, &home.files.list(&home.folder)?)?;
        let fault = (!home.stores()?.is_empty()).then(|| missing(&home.folder));
        return Ok(Standing { config: Config::default(), fault });
    };
    Ok(match parsed(&bytes) {
        Ok(config) => Standing { config, fault: None },
        Err(fault) => Standing { config: Config::default(), fault: Some(unreadable(&home.folder, fault)) },
    })
}

pub fn stored_source(home: &Home, name: &str) -> Result<Option<String>, Fault> {
    check_name(name)?;
    let cache = Cache::new(SOURCE_CACHE);
    let deadline = Deadline::within(home.clock.as_ref(), SOURCE_PATIENCE);
    let io = Io { files: home.files.as_ref(), cache: &cache, deadline };
    match newest(io, &home.store(name)) {
        Ok(manifest) if manifest.number == 0 => Ok(None),
        Ok(manifest) => Ok(Some(manifest.source)),
        Err(Failure::Damaged(_)) => Ok(None),
        Err(failure) => Err(failure.into()),
    }
}

fn missing(folder: &Path) -> String {
    format!("{}: is missing: {LOST}", folder.join(CONFIG).display())
}

fn unreadable(folder: &Path, fault: Fault) -> String {
    format!("{}: {LOST}", fault.at(folder.join(CONFIG).display()))
}

impl Home {
    #[must_use]
    pub fn new(folder: &Path, files: Arc<dyn Files>, clock: Arc<dyn Clock>) -> Self {
        Self { folder: folder.to_owned(), files, clock }
    }

    pub fn read(&self) -> Result<Config, Fault> {
        let Some(bytes) = self.get(CONFIG)? else {
            refuse_foreign(&self.folder, &self.files.list(&self.folder)?)?;
            return Ok(Config::default());
        };
        parsed(&bytes).map_err(|fault| Fault::failed(fault).at(self.folder.join(CONFIG).display()))
    }

    pub fn write(&self, config: &Config) -> Result<(), Fault> {
        self.put(CONFIG, &printed(config))
    }

    pub fn change<T>(&self, change: impl FnOnce(&mut Config) -> Result<T, Fault>) -> Result<T, Fault> {
        let _held = changeable(&self.folder, self.clock.as_ref())?;
        let mut config = self.read()?;
        let changed = change(&mut config)?;
        self.write(&config)?;
        Ok(changed)
    }

    pub fn get(&self, name: &str) -> Result<Option<Vec<u8>>, Fault> {
        let path = self.folder.join(name);
        match self.files.length(&path) {
            Err(Failure::Missing(_)) => Ok(None),
            length => {
                let deadline = Deadline::within(self.clock.as_ref(), LOCK_PATIENCE);
                Ok(Some(self.files.read(&path, 0, length?, deadline)?))
            }
        }
    }

    pub fn put(&self, name: &str, bytes: &[u8]) -> Result<(), Fault> {
        let (draft, path) = (self.folder.join(format!("{name}{DRAFT}")), self.folder.join(name));
        self.remove(&format!("{name}{DRAFT}"))?;
        self.files.write(&draft, bytes)?;
        Ok(self.files.rename(&draft, &path)?)
    }

    pub fn remove(&self, name: &str) -> Result<(), Fault> {
        match self.files.remove(&self.folder.join(name)) {
            Ok(()) | Err(Failure::Missing(_)) => Ok(()),
            Err(failure) => Err(failure.into()),
        }
    }

    #[must_use]
    pub fn store(&self, name: &str) -> PathBuf {
        self.folder.join(STORES).join(name)
    }

    pub fn stores(&self) -> Result<Vec<String>, Fault> {
        Ok(self.files.list(&self.folder.join(STORES))?)
    }

    pub fn erase(&self, name: &str) -> Result<(), Fault> {
        check_name(name)?;
        Ok(self.files.erase(&self.store(name))?)
    }
}

pub(crate) fn changeable(folder: &Path, clock: &dyn Clock) -> Result<Lock, Fault> {
    let started = clock.now();
    loop {
        match Lock::file(&folder.join(CHANGING)) {
            Err(Failure::Owned(_)) if clock.now().since(started) < LOCK_PATIENCE => clock.rest(LOCK_POLL),
            Err(Failure::Owned(_)) => {
                let folder = folder.display();
                return Err(Fault::Failed(format!(
                    "another sift process is changing the configuration in {folder}: try again"
                )));
            }
            held => return Ok(held?),
        }
    }
}

fn refuse_foreign(folder: &Path, held: &[String]) -> Result<(), Fault> {
    let own = |name: &str| name == HOME_LOCK || name == STORES || name.starts_with(DOOR) || name.starts_with(TOKENS);
    let Some(foreign) = held.iter().find(|name| !own(name) && !name.starts_with(CONFIG)) else { return Ok(()) };
    Err(Fault::Refused(format!(
        "{} holds `{foreign}` but no {CONFIG}, so it is no sift 4 home: give an empty or new folder",
        folder.display()
    )))
}

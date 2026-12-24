use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_store::cache::Cache;
use sift_store::failure::Failure;
use sift_store::files::{Files, Io};
use sift_store::lock::Lock;
use sift_store::publish::{newest, of_a_store};
use sift_sync::folder::Folder;

use crate::config::{Config, check_name};
use crate::fault::Fault;
use crate::json::door::FILE as DOOR;
use crate::settings::edit::printed;
use crate::settings::file::parsed;

pub const CONFIG: &str = "sift.toml";
const JSON_CONFIG: &str = "sift.json";
pub const TOKENS: &str = "tokens.json";
pub const PACKAGES: &str = "packages";
pub const RUNTIMES: &str = "runtimes";
pub const NOTE: &str = "home.txt";
pub const DOORLESS: &str = "unstarted.txt";
const DRAFT: &str = ".new";
const STORES: &str = "stores";
pub(crate) const HOME_LOCK: &str = "LOCK";
const CHANGING: &str = "sift.toml.lock";
const LOCK_PATIENCE: Duration = Duration::from_secs(5);
const LOCK_POLL: Duration = Duration::from_millis(20);
const SOURCE_PATIENCE: Duration = Duration::from_secs(5);
const SOURCE_CACHE: u64 = 64 << 10;
const NOT_UTF8: &str = "is not text in UTF-8";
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
    stood(home, &Config::default())
}

pub(crate) fn stood(home: &Home, known: &Config) -> Result<Standing, Fault> {
    let known = !known.collections.is_empty();
    let Some(text) = home.settings()? else {
        let fault = (known || !storeless(home)?).then(|| lost(&home.folder, "is missing"));
        return Ok(Standing { config: Config::default(), fault });
    };
    let blank = text.as_ref().is_ok_and(|text| text.trim().is_empty());
    if blank && (known || !home.stores()?.is_empty()) {
        return Ok(Standing { config: Config::default(), fault: Some(lost(&home.folder, "is empty")) });
    }
    Ok(match text.and_then(|text| parsed(&text)) {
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

pub fn holds_folder(home: &Home, name: &str, folder: &Path) -> Result<bool, Fault> {
    Ok(stored_source(home, name)?.is_some_and(|source| Folder::same(Path::new(&source), folder)))
}

fn lost(folder: &Path, how: &str) -> String {
    format!("{}: {how}: {LOST}", folder.join(CONFIG).display())
}

fn outdated(folder: &Path) -> Fault {
    Fault::Refused(format!(
        "{} holds `{JSON_CONFIG}`, the configuration of an earlier sift 4: delete that file, then add each collection \
         again under its old name and source with `sift add NAME FOLDER`; no store has been erased",
        folder.display()
    ))
}

fn unreadable(folder: &Path, fault: Fault) -> String {
    format!("{}: {LOST}", fault.at(folder.join(CONFIG).display()))
}

fn spoiled(failure: Failure) -> Fault {
    let Failure::Damaged(path) = failure else { return failure.into() };
    let advice = "put a copy of the file back, or delete it and give anew what it held";
    Fault::Failed(format!("{}: the drive does not give back what the file holds: {advice}", path.display()))
}

impl Home {
    #[must_use]
    pub fn new(folder: &Path, files: Arc<dyn Files>, clock: Arc<dyn Clock>) -> Self {
        Self { folder: folder.to_owned(), files, clock }
    }

    pub fn read(&self) -> Result<Config, Fault> {
        let Some(text) = self.settings()? else {
            storeless(self)?;
            return Ok(Config::default());
        };
        let read = text.and_then(|text| parsed(&text));
        read.map_err(|fault| Fault::failed(fault).at(self.folder.join(CONFIG).display()))
    }

    pub fn write(&self, config: &Config) -> Result<(), Fault> {
        let before = self.settings()?.transpose()?;
        self.put(CONFIG, printed(before.as_deref(), config)?.as_bytes())
    }

    fn settings(&self) -> Result<Option<Result<String, Fault>>, Fault> {
        let Some(bytes) = self.get(CONFIG)? else {
            let earlier = self.files.list(&self.folder)?.iter().any(|name| name == JSON_CONFIG);
            return if earlier { Err(outdated(&self.folder)) } else { Ok(None) };
        };
        Ok(Some(String::from_utf8(bytes).map_err(|error| Fault::Refused(format!("{NOT_UTF8}: {error}")))))
    }

    pub fn get(&self, name: &str) -> Result<Option<Vec<u8>>, Fault> {
        let path = self.folder.join(name);
        let deadline = Deadline::within(self.clock.as_ref(), LOCK_PATIENCE);
        loop {
            let length = match self.files.length(&path) {
                Err(Failure::Missing(_)) => return Ok(None),
                length => length.map_err(spoiled)?,
            };
            let read = self.files.read(&path, 0, length, deadline);
            if self.files.length(&path) == Ok(length) {
                return Ok(Some(read.map_err(spoiled)?));
            }
            if deadline.passed(self.clock.as_ref()) {
                let path = path.display();
                return Err(Fault::Failed(format!("{path} changes without a pause: end the program that writes it")));
            }
        }
    }

    pub fn put(&self, name: &str, bytes: &[u8]) -> Result<(), Fault> {
        let (draft, path) = (self.folder.join(format!("{name}{DRAFT}")), self.folder.join(name));
        self.remove(&format!("{name}{DRAFT}"))?;
        self.files.write(&draft, bytes)?;
        self.files.rename(&draft, &path)?;
        Ok(self.files.settle(&self.folder)?)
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

fn storeless(home: &Home) -> Result<bool, Fault> {
    let stores = home.stores()?;
    let holds = |name: &String, wanted: fn(&[String]) -> bool| {
        home.files.list(&home.store(name)).is_ok_and(|held| wanted(&held))
    };
    if stores.iter().any(|name| holds(name, |held| held.iter().any(|entry| of_a_store(entry)))) {
        return Ok(false);
    }
    if let Some(name) = stores.iter().find(|name| holds(name, |held| !held.is_empty())) {
        return Err(foreign(&home.folder, &format!("{STORES}/{name}")));
    }
    refuse_foreign(&home.folder, &home.files.list(&home.folder)?)?;
    Ok(true)
}

fn refuse_foreign(folder: &Path, held: &[String]) -> Result<(), Fault> {
    let whole = [HOME_LOCK, STORES, PACKAGES, RUNTIMES];
    let own = |name: &str| {
        whole.contains(&name) || [CONFIG, DOOR, TOKENS, NOTE, DOORLESS].iter().any(|own| name.starts_with(own))
    };
    held.iter().find(|name| !own(name)).map_or(Ok(()), |name| Err(foreign(folder, name)))
}

fn foreign(folder: &Path, held: &str) -> Fault {
    Fault::Refused(format!(
        "{} holds `{held}` but no {CONFIG}, so it is no sift 4 home: give an empty or new folder",
        folder.display()
    ))
}

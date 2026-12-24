use std::cmp::Reverse;
use std::collections::BTreeSet;
use std::io::{self, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline};
use sift_fetch::abreast::{LoadOrder, abreast};
use sift_fetch::fetch::{Fetching, Load, Places, STAGING};
use sift_fetch::progress::{Onlooker, Silent};
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::offered::{FilePin, Provided};
use sift_model::package::{Package, Trust};
use sift_store::disk::Disk;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::depot::Depot;
use sift_testkit::tiny::{TinyModel, packaged};

pub(crate) type Tried<T> = Result<T, Box<dyn std::error::Error>>;

pub(crate) const PATIENCE: Duration = Duration::from_secs(30);
pub(crate) const CHECKING: Duration = Duration::from_mins(10);
pub(crate) const NAME: &str = "tiny";

type Meddle = dyn Fn(&Download<'_>) -> Option<Result<Arrival, Unreached>> + Send + Sync;

pub(crate) struct Meddled<'a> {
    depot: &'a Depot,
    meddle: Box<Meddle>,
    heard: Mutex<Vec<String>>,
}

impl<'a> Meddled<'a> {
    pub(crate) fn over(
        depot: &'a Depot,
        meddle: impl Fn(&Download<'_>) -> Option<Result<Arrival, Unreached>> + Send + Sync + 'static,
    ) -> Self {
        Self { depot, meddle: Box::new(meddle), heard: Mutex::default() }
    }

    pub(crate) fn heard(&self) -> Vec<String> {
        locked(&self.heard).clone()
    }
}

impl Transport for Meddled<'_> {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        locked(&self.heard).push(format!("{}@{}", asked.address, asked.from));
        (self.meddle)(asked).unwrap_or_else(|| self.depot.ask(asked))
    }
}

pub(crate) fn replied(answered: Served, bytes: Vec<u8>) -> Arrival {
    Arrival { answered, body: Box::new(Cursor::new(bytes)) }
}

struct Breaking {
    kind: io::ErrorKind,
    text: &'static str,
}

impl Read for Breaking {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(self.kind, self.text))
    }
}

pub(crate) fn broken_after(bytes: Vec<u8>, kind: io::ErrorKind, text: &'static str) -> Arrival {
    let body = Cursor::new(bytes).chain(Breaking { kind, text });
    Arrival { answered: Served::Whole, body: Box::new(body) }
}

pub(crate) struct Stocked {
    pub(crate) home: tempfile::TempDir,
    pub(crate) packages: PathBuf,
    pub(crate) staging: PathBuf,
    pub(crate) source: PathBuf,
    pub(crate) depot: Depot,
    pub(crate) files: Disk,
    pub(crate) clock: Arc<Still>,
}

pub(crate) fn stocked() -> Tried<Stocked> {
    let home = tempfile::tempdir()?;
    let source = packaged(&home.path().join("made"), TinyModel::Qwen3)?;
    let depot = Depot::stocked(&source, NAME, Purpose::Embedding)?;
    let clock = Arc::new(Still::default());
    let ticking: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let packages = home.path().join("packages");
    let staging = packages.join(STAGING);
    Ok(Stocked { home, packages, staging, source, depot, files: Disk::from(ticking), clock })
}

impl Stocked {
    pub(crate) fn stage(&self) -> PathBuf {
        self.staging.join(self.depot.entry().hash)
    }

    pub(crate) fn place(&self) -> PathBuf {
        self.packages.join(self.depot.entry().hash)
    }

    pub(crate) const fn entry(&self) -> Provided {
        *self.depot.entry()
    }

    pub(crate) fn largest(&self) -> Tried<FilePin> {
        let pins = self.depot.entry().files.iter();
        Ok(*pins.max_by_key(|pin| pin.length).ok_or("a package without files")?)
    }

    pub(crate) fn fetching_over<'a>(&'a self, transport: &'a dyn Transport, files: &'a dyn Files) -> Fetching<'a> {
        Fetching {
            files,
            transport,
            clock: self.clock.as_ref(),
            places: Places { shelf: &self.packages, staging: &self.staging },
            patience: PATIENCE,
            checking: CHECKING,
        }
    }

    pub(crate) fn fetch(&self, transport: &dyn Transport) -> Result<PathBuf, Unfetched> {
        fetched(&self.fetching_over(transport, &self.files), &self.entry(), &mut Silent)
    }

    pub(crate) fn top(&self) -> Vec<String> {
        let names = self.names().into_iter().map(|name| name.split('/').next().unwrap_or_default().to_owned());
        names.collect::<BTreeSet<_>>().into_iter().collect()
    }

    pub(crate) fn leftovers(&self, pin: &FilePin) -> Tried<Vec<String>> {
        let place = self.stage().join(pin.name);
        let leaf = place.file_name().map_or_default(|name| name.to_string_lossy().into_owned());
        let listed = listed_in(self, place.parent().ok_or("a file without a folder")?)?;
        Ok(listed.into_iter().filter(|name| name.starts_with(&leaf)).collect())
    }

    pub(crate) fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.depot.entry().files.iter().map(|pin| pin.name.to_owned()).collect();
        names.sort_unstable();
        names
    }
}

pub(crate) fn fetched(
    fetching: &Fetching<'_>,
    load: &dyn Load,
    onlooker: &mut dyn Onlooker,
) -> Result<PathBuf, Unfetched> {
    let mut placed = abreast(&[LoadOrder { fetching: *fetching, load }], 1, onlooker);
    placed.pop().unwrap_or_else(|| Ok(PathBuf::new()))
}

pub(crate) fn address_of(stock: &Stocked, pin: &FilePin) -> String {
    format!("{}/{}", stock.depot.entry().address(), pin.name)
}

pub(crate) fn largest_first(stock: &Stocked) -> Vec<FilePin> {
    let mut pins = stock.depot.entry().files.to_vec();
    pins.sort_by_key(|pin| Reverse(pin.length));
    pins
}

pub(crate) fn whole_asks(stock: &Stocked) -> Vec<String> {
    largest_first(stock).iter().map(|pin| format!("{}@0", address_of(stock, pin))).collect()
}

pub(crate) fn asks_from(stock: &Stocked, broken: &FilePin, held: u64) -> Vec<String> {
    let pins = largest_first(stock);
    pins.iter()
        .skip_while(|pin| pin.name != broken.name)
        .map(|pin| {
            let from = if pin.name == broken.name { held } else { 0 };
            format!("{}@{from}", address_of(stock, pin))
        })
        .collect()
}

pub(crate) fn opens_at(stock: &Stocked, files: &dyn Files, place: &Path) -> bool {
    let deadline = Deadline::within(stock.clock.as_ref(), PATIENCE);
    Package::open(files, place, Trust::Contents, deadline).is_ok()
}

pub(crate) fn listed_in(stock: &Stocked, folder: &Path) -> Tried<Vec<String>> {
    Ok(stock.files.list(folder)?)
}

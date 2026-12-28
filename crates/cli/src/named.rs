use std::collections::BTreeMap;
use std::path::{Path, PathBuf, absolute};
use std::time::Duration;

use sift_core::time::{Clock, Deadline, Moment};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, PACKAGES, RUNTIMES};
use sift_engine::models::MODEL_LOADING;
use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::fetch::{Load, STAGING, WordsLoad, present};
use sift_fetch::libraries::{RouteLibraries, sweep};
use sift_fetch::named::{Bringing, CHECK_PATIENCE, Dial, STALL_PATIENCE, ShelvedLoad, shelved};
use sift_fetch::progress::{Arrived, Headway, Onlooker};
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::libraries::{Libraries, ModelRoute, folder};
use sift_model::offered::{Provided, lookup, plain};
use sift_model::package::Trust;
use sift_model::supplied::HERE;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;

pub type Deliveries = BTreeMap<String, Delivery>;

pub struct Delivery {
    pub placed: Result<PathBuf, Unfetched>,
    pub took: Option<Duration>,
}

const NO_FOLDER: &str = "and no folder of that name is here";

pub struct Offering<'a> {
    pub entries: &'a [Provided],
    pub libraries: &'a [Libraries],
    pub dial: Dial<'a>,
    pub onlooker: &'a mut dyn Onlooker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parcel<'a> {
    pub entry: &'a Provided,
    pub place: PathBuf,
    pub here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whereabouts<'a> {
    Folder(PathBuf),
    Offered(Parcel<'a>),
}

#[derive(Clone, Copy)]
pub struct Packages<'a> {
    pub home: &'a Home,
    pub entries: &'a [Provided],
    pub trust: Trust<'a>,
}

fn unlisted(unfit: &Unfit) -> Fault {
    let unknown = matches!(unfit, Unfit::Unlisted { .. });
    if unknown { Fault::Refused(format!("{unfit}, {NO_FOLDER}")) } else { Fault::failed(unfit) }
}

pub(crate) fn place(home: &Home, entry: &Provided) -> PathBuf {
    home.folder.join(PACKAGES).join(entry.hash)
}

impl<'a> Packages<'a> {
    pub fn whereabouts(&self, written: &Path, kind: Purpose) -> Result<Whereabouts<'a>, Fault> {
        let named = written.to_str().filter(|text| plain(text) && !written.is_dir());
        let Some(name) = named else { return Ok(Whereabouts::Folder(absolute(written).map_err(Fault::refused)?)) };
        self.offered(lookup(self.entries, name, kind).map_err(|unfit| unlisted(&unfit))?)
    }

    pub(crate) fn held(&self, folder: &Path) -> Result<Whereabouts<'a>, Fault> {
        let moved = |entry: &Provided| !folder.exists() && folder.ends_with(Path::new(PACKAGES).join(entry.hash));
        let entry = self.entries.iter().find(|entry| Folder::same(&place(self.home, entry), folder) || moved(entry));
        entry.map_or_else(|| Ok(Whereabouts::Folder(folder.to_owned())), |entry| self.offered(entry))
    }

    pub(crate) fn offered(&self, entry: &'a Provided) -> Result<Whereabouts<'a>, Fault> {
        let place = place(self.home, entry);
        let patience = if matches!(self.trust, Trust::Contents) { CHECK_PATIENCE } else { MODEL_LOADING };
        let deadline = Deadline::within(self.home.clock.as_ref(), patience);
        let here = present(self.home.files.as_ref(), &place, self.trust, deadline).map_err(Fault::failed)?;
        Ok(Whereabouts::Offered(Parcel { entry, place, here }))
    }

    pub(crate) fn callable(&self, parcel: Parcel<'a>) -> Result<Parcel<'a>, Fault> {
        let deadline = Deadline::within(self.home.clock.as_ref(), MODEL_LOADING);
        let words = WordsLoad::new(parcel.entry);
        let here =
            parcel.here || words.whole(self.home.files.as_ref(), &parcel.place, deadline).map_err(Fault::failed)?;
        Ok(Parcel { here, ..parcel })
    }
}

struct Stopwatch<'a> {
    clock: &'a dyn Clock,
    began: Moment,
    took: BTreeMap<String, Duration>,
    onlooker: &'a mut dyn Onlooker,
}

impl Onlooker for Stopwatch<'_> {
    fn tell(&mut self, step: &Arrived<'_>) {
        if step.headway != Headway::Arriving {
            self.took.insert(step.load.to_owned(), self.clock.now().since(self.began));
        }
        self.onlooker.tell(step);
    }
}

struct Shelves {
    runtimes: PathBuf,
    packages: PathBuf,
}

impl Shelves {
    fn of(home: &Home) -> Self {
        Self { runtimes: home.folder.join(RUNTIMES), packages: home.folder.join(PACKAGES) }
    }

    fn loads<'a>(&'a self, libraries: &'a [RouteLibraries<'a>], packages: &[&'a dyn Load]) -> Vec<ShelvedLoad<'a>> {
        let supplied = libraries.iter().map(|load| -> ShelvedLoad<'a> { ShelvedLoad { shelf: &self.runtimes, load } });
        let provided = packages.iter().map(|entry| ShelvedLoad { shelf: &self.packages, load: *entry });
        supplied.chain(provided).collect()
    }
}

pub(crate) fn room(home: &Home, libraries: &[RouteLibraries<'_>], packages: &[&dyn Load]) -> Result<u64, Unfetched> {
    let mut room = 0_u64;
    for ShelvedLoad { shelf, load } in Shelves::of(home).loads(libraries, packages) {
        let stage = shelf.join(STAGING).join(load.staged());
        room = room.saturating_add(load.room(home.files.as_ref(), &stage)?);
    }
    Ok(room)
}

pub fn hauled(
    home: &Home,
    libraries: &[RouteLibraries<'_>],
    packages: &[&dyn Load],
    offering: &mut Offering<'_>,
) -> Deliveries {
    let shelves = Shelves::of(home);
    let shelvings = shelves.loads(libraries, packages);
    if shelvings.is_empty() {
        return Deliveries::new();
    }
    let bringing = Bringing {
        files: home.files.as_ref(),
        clock: home.clock.as_ref(),
        dial: offering.dial,
        patience: STALL_PATIENCE,
        checking: CHECK_PATIENCE,
        at_once: FILES_AT_ONCE,
    };
    let (clock, onlooker) = (bringing.clock, &mut *offering.onlooker);
    let mut watch = Stopwatch { clock, began: clock.now(), took: BTreeMap::new(), onlooker };
    let placed = shelved(&bringing, &shelvings, &mut watch);
    let labels = shelvings.iter().map(|shelving| shelving.load.label().to_owned());
    labels
        .zip(placed)
        .map(|(label, placed)| (label.clone(), Delivery { placed, took: watch.took.remove(&label) }))
        .collect()
}

pub(crate) fn tidy(
    home: &Home,
    route: ModelRoute,
    brought: Option<&Path>,
    tables: &[Libraries],
) -> Result<(), Unfetched> {
    let _held = match Lock::hold(&home.folder) {
        Ok(held) => held,
        Err(Failure::Owned(_)) => return Ok(()),
        Err(failure) => return Err(failure.into()),
    };
    let stays = |libraries: &&Libraries| brought.is_none() || libraries.route != route;
    let named = tables.iter().filter(|libraries| libraries.system == HERE).filter(stays);
    let folders = named.flat_map(|libraries| libraries.kinds().into_iter().map(|kind| folder(libraries.route, &kind)));
    let made = brought.and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned());
    let kept: Vec<String> = folders.chain(made).collect();
    sweep(home.files.as_ref(), &home.folder.join(RUNTIMES), &kept)
}

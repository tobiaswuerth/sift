use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline, Moment};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, RUNTIMES};
use sift_engine::models::MODEL_LOADING;
use sift_fetch::abreast::FILES_AT_ONCE;
use sift_fetch::fetch::{Load, STAGING, WordsLoad, present};
use sift_fetch::libraries::{RouteLibraries, sweep};
use sift_fetch::named::{Bringing, CHECK_PATIENCE, Dial, STALL_PATIENCE, ShelvedLoad, shelved};
use sift_fetch::progress::{Arrived, Headway, Onlooker};
use sift_fetch::unfetched::Unfetched;
use sift_model::libraries::{Libraries, ModelRoute, folder};
use sift_model::offered::Provided;
use sift_model::package::Trust;
use sift_model::supplied::HERE;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_sync::folder::Folder;

use crate::models::{ModelRole, ROLES};
use crate::offers::{ModelOffered, offers};

pub type Deliveries = BTreeMap<String, Delivery>;

pub struct Delivery {
    pub placed: Result<PathBuf, Unfetched>,
    pub took: Option<Duration>,
}

pub struct Offering<'a> {
    pub entries: &'a [Provided],
    pub libraries: &'a [Libraries],
    pub dial: Dial<'a>,
    pub onlooker: &'a mut dyn Onlooker,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PartParcel<'a> {
    pub(crate) entry: &'a Provided,
    pub(crate) here: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Parcel<'a> {
    pub(crate) name: &'a str,
    pub(crate) shelf: PathBuf,
    pub(crate) place: PathBuf,
    pub(crate) parts: Vec<PartParcel<'a>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Whereabouts<'a> {
    Folder(PathBuf),
    Offered(Parcel<'a>),
}

#[derive(Clone, Copy)]
pub(crate) struct Packages<'a> {
    pub(crate) home: &'a Home,
    pub(crate) entries: &'a [Provided],
    pub(crate) trust: Trust<'a>,
}

impl Parcel<'_> {
    pub(crate) fn here(&self) -> bool {
        self.parts.iter().all(|part| part.here)
    }
}

impl<'a> Packages<'a> {
    pub(crate) fn offers(&self, role: ModelRole) -> Vec<ModelOffered<'a>> {
        offers(self.entries, role)
    }

    fn lies(&self, offer: &ModelOffered<'_>, folder: &Path) -> bool {
        Folder::same(&self.home.folder.join(&offer.place), folder)
    }

    pub(crate) fn named(&self, folder: &Path) -> Option<&'a str> {
        let mut offers = ROLES.into_iter().flat_map(|role| self.offers(role));
        offers.find(|offer| self.lies(offer, folder)).map(|offer| offer.name)
    }

    pub(crate) fn held(&self, folder: &Path, role: ModelRole) -> Result<Whereabouts<'a>, Fault> {
        let moved = |offer: &ModelOffered<'_>| !folder.exists() && folder.ends_with(&offer.place);
        let offer = self.offers(role).into_iter().find(|offer| self.lies(offer, folder) || moved(offer));
        offer.map_or_else(|| Ok(Whereabouts::Folder(folder.to_owned())), |offer| self.offered(&offer))
    }

    pub(crate) fn offered(&self, offer: &ModelOffered<'a>) -> Result<Whereabouts<'a>, Fault> {
        let patience = if matches!(self.trust, Trust::Contents) { CHECK_PATIENCE } else { MODEL_LOADING };
        let within = |under: &Path| self.home.folder.join(under);
        let (name, parts) = (offer.name, Vec::new());
        let mut parcel = Parcel { name, shelf: within(&offer.shelf), place: within(&offer.place), parts };
        for entry in &offer.parts {
            let deadline = Deadline::within(self.home.clock.as_ref(), patience);
            let place = parcel.shelf.join(entry.hash);
            let here = present(self.home.files.as_ref(), &place, self.trust, deadline).map_err(Fault::failed)?;
            parcel.parts.push(PartParcel { entry, here });
        }
        Ok(Whereabouts::Offered(parcel))
    }

    pub(crate) fn callable(&self, mut parcel: Parcel<'a>) -> Result<Parcel<'a>, Fault> {
        for part in parcel.parts.iter_mut().filter(|part| !part.here) {
            let deadline = Deadline::within(self.home.clock.as_ref(), MODEL_LOADING);
            let place = parcel.shelf.join(part.entry.hash);
            let words = WordsLoad::new(part.entry).whole(self.home.files.as_ref(), &place, deadline);
            part.here = words.map_err(Fault::failed)?;
        }
        Ok(parcel)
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

fn loads<'a>(
    runtimes: &'a Path,
    libraries: &'a [RouteLibraries<'a>],
    packages: &[ShelvedLoad<'a>],
) -> Vec<ShelvedLoad<'a>> {
    let supplied = libraries.iter().map(|load| -> ShelvedLoad<'a> { ShelvedLoad { shelf: runtimes, load } });
    supplied.chain(packages.iter().copied()).collect()
}

pub(crate) fn room(
    home: &Home,
    libraries: &[RouteLibraries<'_>],
    packages: &[ShelvedLoad<'_>],
) -> Result<u64, Unfetched> {
    let mut room = 0_u64;
    for ShelvedLoad { shelf, load } in loads(&home.folder.join(RUNTIMES), libraries, packages) {
        let stage = shelf.join(STAGING).join(load.staged());
        room = room.saturating_add(load.room(home.files.as_ref(), &stage)?);
    }
    Ok(room)
}

pub fn hauled(
    home: &Home,
    libraries: &[RouteLibraries<'_>],
    packages: &[ShelvedLoad<'_>],
    offering: &mut Offering<'_>,
) -> Deliveries {
    let runtimes = home.folder.join(RUNTIMES);
    let shelvings = loads(&runtimes, libraries, packages);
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

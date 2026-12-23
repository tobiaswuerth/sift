use std::path::{Path, PathBuf};
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::offered::Provided;
use sift_model::package::{Package, Trust};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::lock::Lock;

use crate::progress::{Onlooker, Rate};
use crate::staged::{PinnedFile, Staging, Telling, owed};
use crate::transport::Transport;
use crate::unfetched::{Marred, Unfetched};

pub const STAGING: &str = ".staging";
pub(crate) const LOCK_SUFFIX: &str = ".lock";

#[derive(Clone, Copy)]
pub struct Places<'a> {
    pub shelf: &'a Path,
    pub staging: &'a Path,
}

#[derive(Clone, Copy)]
pub struct Fetching<'a> {
    pub files: &'a dyn Files,
    pub transport: &'a dyn Transport,
    pub clock: &'a dyn Clock,
    pub places: Places<'a>,
    pub patience: Duration,
    pub checking: Duration,
}

pub fn present(files: &dyn Files, place: &Path, trust: Trust, deadline: Deadline) -> Result<bool, Unfetched> {
    let Err(unfit) = Package::open(files, place, trust, deadline) else { return Ok(true) };
    if let Unfit::Unreadable(failure) = unfit
        && !matches!(failure, Failure::Missing(_) | Failure::Damaged(_))
    {
        return Err(Unfetched::Stored(failure));
    }
    Ok(false)
}

pub trait Load {
    fn label(&self) -> &str;
    fn folder(&self) -> &str;
    fn whole(&self, files: &dyn Files, place: &Path, deadline: Deadline) -> Result<bool, Unfetched>;
    fn room(&self, files: &dyn Files, stage: &Path) -> Result<u64, Unfetched>;
    fn stage(&self, staging: &Staging<'_>, stage: &Path, telling: &mut Telling<'_>) -> Result<(), Unfetched>;
}

impl Load for Provided {
    fn label(&self) -> &str {
        self.name
    }

    fn folder(&self) -> &str {
        self.hash
    }

    fn whole(&self, files: &dyn Files, place: &Path, deadline: Deadline) -> Result<bool, Unfetched> {
        present(files, place, Trust::Contents, deadline)
    }

    fn room(&self, files: &dyn Files, stage: &Path) -> Result<u64, Unfetched> {
        let mut arriving = 0_u64;
        let mut joining = 0_u64;
        for pin in self.files {
            let owed = owed(files, &stage.join(pin.name), pin.length)?;
            arriving = arriving.saturating_add(owed.arriving);
            joining = joining.max(owed.joining);
        }
        Ok(arriving.saturating_add(joining))
    }

    fn stage(&self, staging: &Staging<'_>, stage: &Path, telling: &mut Telling<'_>) -> Result<(), Unfetched> {
        let base = self.address();
        for pin in self.files {
            let address = format!("{base}/{}", pin.name);
            let wanted =
                PinnedFile { name: pin.name, address: &address, slice: None, length: pin.length, hash: Some(pin.hash) };
            staging.stage(&stage.join(pin.name), &wanted, telling)?;
        }
        Ok(())
    }
}

impl Fetching<'_> {
    fn whole(&self, load: &dyn Load, place: &Path) -> Result<bool, Unfetched> {
        load.whole(self.files, place, Deadline::within(self.clock, self.checking))
    }

    fn roomy(&self, load: &dyn Load, stage: &Path) -> Result<(), Unfetched> {
        let needed = load.room(self.files, stage)?;
        let free = self.files.free(self.places.staging)?;
        if free >= needed {
            return Ok(());
        }
        Err(Unfetched::Cramped { folder: self.places.staging.to_owned(), needed, free })
    }

    fn place(&self, load: &dyn Load, stage: &Path, place: &Path) -> Result<(), Unfetched> {
        self.files.settle(stage)?;
        if self.whole(load, stage)? {
            self.files.erase(place)?;
            return Ok(self.files.rename(stage, place)?);
        }
        self.files.erase(stage)?;
        Err(Unfetched::Marred { file: load.label().to_owned(), how: Marred::Mismatched })
    }
}

pub fn fetched(fetching: &Fetching<'_>, load: &dyn Load, progress: &mut dyn Onlooker) -> Result<PathBuf, Unfetched> {
    let place = fetching.places.shelf.join(load.folder());
    if fetching.whole(load, &place)? { Ok(place) } else { Ok(obtained(fetching, load, progress)?.place) }
}

pub(crate) struct Obtained {
    pub(crate) place: PathBuf,
    _lock: Lock,
}

pub(crate) fn obtained(
    fetching: &Fetching<'_>,
    load: &dyn Load,
    progress: &mut dyn Onlooker,
) -> Result<Obtained, Unfetched> {
    let place = fetching.places.shelf.join(load.folder());
    let stage = fetching.places.staging.join(load.folder());
    let lock = fetching.places.staging.join(format!("{}{LOCK_SUFFIX}", load.folder()));
    let busy = |failure: Failure| {
        let owned = matches!(failure, Failure::Owned(_));
        if owned { Unfetched::Busy { label: load.label().to_owned() } } else { Unfetched::Stored(failure) }
    };
    let held = Obtained { place, _lock: Lock::file(&lock).map_err(busy)? };
    if fetching.whole(load, &held.place)? {
        return Ok(held);
    }
    fetching.roomy(load, &stage)?;
    let staging = Staging {
        files: fetching.files,
        transport: fetching.transport,
        clock: fetching.clock,
        patience: fetching.patience,
    };
    let mut telling = Telling { pace: Rate::begin(fetching.clock), progress };
    load.stage(&staging, &stage, &mut telling)?;
    fetching.place(load, &stage, &held.place)?;
    Ok(held)
}

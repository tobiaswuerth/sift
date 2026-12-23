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

pub const PACKAGES: &str = "packages";
pub const STAGING: &str = ".staging";
const LOCK_SUFFIX: &str = ".lock";
const WHOLE_PACKAGE: &str = "the package";

#[derive(Clone, Copy)]
pub struct Places<'a> {
    pub packages: &'a Path,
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

pub(crate) fn present(files: &dyn Files, place: &Path, deadline: Deadline) -> Result<bool, Unfetched> {
    let Err(unfit) = Package::open(files, place, Trust::Contents, deadline) else { return Ok(true) };
    if let Unfit::Unreadable(failure) = unfit
        && !matches!(failure, Failure::Missing(_) | Failure::Damaged(_))
    {
        return Err(Unfetched::Stored(failure));
    }
    Ok(false)
}

impl Fetching<'_> {
    fn present(&self, place: &Path) -> Result<bool, Unfetched> {
        present(self.files, place, Deadline::within(self.clock, self.checking))
    }

    fn roomy(&self, stage: &Path, entry: &Provided) -> Result<(), Unfetched> {
        let mut arriving = 0_u64;
        let mut joining = 0_u64;
        for pin in entry.files {
            let owed = owed(self.files, &stage.join(pin.name), pin)?;
            arriving = arriving.saturating_add(owed.arriving);
            joining = joining.max(owed.joining);
        }
        let needed = arriving.saturating_add(joining);
        let free = self.files.free(self.places.staging)?;
        if free >= needed {
            return Ok(());
        }
        Err(Unfetched::Cramped { folder: self.places.staging.to_owned(), needed, free })
    }

    fn place(&self, stage: &Path, place: &Path) -> Result<(), Unfetched> {
        self.files.settle(stage)?;
        if self.present(stage)? {
            return Ok(self.files.rename(stage, place)?);
        }
        self.files.erase(stage)?;
        Err(Unfetched::Marred { file: WHOLE_PACKAGE.to_owned(), how: Marred::Mismatched })
    }
}

pub fn fetched(fetching: &Fetching<'_>, entry: &Provided, progress: &mut dyn Onlooker) -> Result<PathBuf, Unfetched> {
    let place = fetching.places.packages.join(entry.hash);
    if fetching.present(&place)? { Ok(place) } else { obtained(fetching, entry, progress) }
}

pub(crate) fn obtained(
    fetching: &Fetching<'_>,
    entry: &Provided,
    progress: &mut dyn Onlooker,
) -> Result<PathBuf, Unfetched> {
    let place = fetching.places.packages.join(entry.hash);
    let stage = fetching.places.staging.join(entry.hash);
    let lock = fetching.places.staging.join(format!("{}{LOCK_SUFFIX}", entry.hash));
    let busy = |failure: Failure| {
        let owned = matches!(failure, Failure::Owned(_));
        if owned { Unfetched::Busy { package: entry.name.to_owned() } } else { Unfetched::Stored(failure) }
    };
    let _held = Lock::file(&lock).map_err(busy)?;
    if fetching.present(&place)? {
        return Ok(place);
    }
    fetching.files.erase(&place)?;
    fetching.roomy(&stage, entry)?;
    let staging = Staging {
        files: fetching.files,
        transport: fetching.transport,
        clock: fetching.clock,
        patience: fetching.patience,
    };
    let mut telling = Telling { pace: Rate::begin(fetching.clock), progress };
    let base = entry.address();
    for pin in entry.files {
        let address = format!("{base}/{}", pin.name);
        staging.stage(&stage, &PinnedFile { address: &address, pin }, &mut telling)?;
    }
    fetching.place(&stage, &place)?;
    Ok(place)
}

use std::path::Path;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::offered::{FilePin, Provided};
use sift_model::package::{Package, Trust};
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::progress::LoadTally;
use crate::staged::{PinnedFile, Staging, owed};
use crate::transport::Transport;
use crate::unfetched::Unfetched;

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

pub trait LoadFile: Send {
    fn address(&self) -> &str;
    fn arriving(&self) -> u64;
    fn name(&self) -> &str;
    fn stage(&self, staging: &Staging<'_>, place: &Path, tally: &LoadTally<'_>) -> Result<(), Unfetched>;
}

pub trait Load: Sync {
    fn label(&self) -> &str;
    fn folder(&self) -> &str;
    fn whole(&self, files: &dyn Files, place: &Path, deadline: Deadline) -> Result<bool, Unfetched>;
    fn room(&self, files: &dyn Files, stage: &Path) -> Result<u64, Unfetched>;
    fn shares(&self) -> Vec<Box<dyn LoadFile + '_>>;
}

struct PackageFile<'a> {
    address: String,
    pin: &'a FilePin,
}

fn packaged<'a>(package: &Provided, pin: &'a FilePin) -> Box<dyn LoadFile + 'a> {
    Box::new(PackageFile { address: format!("{}/{}", package.address(), pin.name), pin })
}

impl LoadFile for PackageFile<'_> {
    fn address(&self) -> &str {
        &self.address
    }

    fn arriving(&self) -> u64 {
        self.pin.length
    }

    fn name(&self) -> &str {
        self.pin.name
    }

    fn stage(&self, staging: &Staging<'_>, place: &Path, tally: &LoadTally<'_>) -> Result<(), Unfetched> {
        let FilePin { name, length, hash } = *self.pin;
        let wanted = PinnedFile { name, address: &self.address, slice: None, length, hash: Some(hash) };
        staging.stage(place, &wanted, tally)
    }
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
        let mut room = 0_u64;
        for pin in self.files {
            let owed = owed(files, &stage.join(pin.name), pin.length)?;
            room = room.saturating_add(owed.arriving).saturating_add(owed.joining);
        }
        Ok(room)
    }

    fn shares(&self) -> Vec<Box<dyn LoadFile + '_>> {
        self.files.iter().map(|pin| packaged(self, pin)).collect()
    }
}

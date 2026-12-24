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

fn misfit(files: &dyn Files, place: &Path, trust: Trust, deadline: Deadline) -> Result<Option<Unfit>, Unfetched> {
    match Package::open(files, place, trust, deadline) {
        Ok(_package) => Ok(None),
        Err(Unfit::Unreadable(failure)) if !matches!(failure, Failure::Missing(_) | Failure::Damaged(_)) => {
            Err(Unfetched::Stored(failure))
        }
        Err(unfit) => Ok(Some(unfit)),
    }
}

pub fn present(files: &dyn Files, place: &Path, trust: Trust, deadline: Deadline) -> Result<bool, Unfetched> {
    Ok(misfit(files, place, trust, deadline)?.is_none())
}

fn mismatched(label: &str) -> Unfetched {
    Unfetched::Marred { file: label.to_owned(), how: Marred::Mismatched }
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
    fn prove(&self, files: &dyn Files, stage: &Path, deadline: Deadline) -> Result<(), Unfetched> {
        if self.whole(files, stage, deadline)? { Ok(()) } else { Err(mismatched(self.label())) }
    }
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

    fn prove(&self, files: &dyn Files, stage: &Path, deadline: Deadline) -> Result<(), Unfetched> {
        match misfit(files, stage, Trust::Contents, deadline)? {
            None => Ok(()),
            Some(Unfit::Unreadable(_) | Unfit::Altered { .. }) => Err(mismatched(self.name)),
            Some(unfit) => Err(Unfetched::Unopened { label: self.name.to_owned(), unfit }),
        }
    }

    fn room(&self, files: &dyn Files, stage: &Path) -> Result<u64, Unfetched> {
        let mut room = 0_u64;
        for pin in self.files {
            room = room.saturating_add(owed(files, &stage.join(pin.name), pin.length)?);
        }
        Ok(room)
    }

    fn shares(&self) -> Vec<Box<dyn LoadFile + '_>> {
        self.files.iter().map(|pin| packaged(self, pin)).collect()
    }
}

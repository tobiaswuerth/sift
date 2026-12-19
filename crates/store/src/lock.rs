use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

use crate::disk::{checked, created};
use crate::failure::Failure;

pub struct Lock {
    _held: File,
}

impl Lock {
    pub fn hold(folder: &Path) -> Result<Self, Failure> {
        Self::file(&folder.join("LOCK")).map_err(|failure| {
            if matches!(failure, Failure::Owned(_)) { Failure::Owned(folder.to_owned()) } else { failure }
        })
    }

    pub fn file(path: &Path) -> Result<Self, Failure> {
        let file = created(path, OpenOptions::new().write(true).create(true).truncate(false))?;
        let locked = file.try_lock();
        if matches!(locked, Err(TryLockError::WouldBlock)) {
            return Err(Failure::Owned(path.to_owned()));
        }
        checked(locked.map_err(io::Error::from), path)?;
        Ok(Self { _held: file })
    }
}

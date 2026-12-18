use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;

use crate::disk::created;
use crate::failure::Failure;

pub struct Lock {
    _held: File,
}

impl Lock {
    pub fn hold(folder: &Path) -> Result<Self, Failure> {
        Self::file(&folder.join("LOCK")).map_err(|failure| match failure {
            Failure::Owned(_) => Failure::Owned(folder.to_owned()),
            other => other,
        })
    }

    pub fn file(path: &Path) -> Result<Self, Failure> {
        let file = created(path, OpenOptions::new().write(true).create(true).truncate(false))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _held: file }),
            Err(TryLockError::WouldBlock) => Err(Failure::Owned(path.to_owned())),
            Err(TryLockError::Error(error)) => {
                Err(Failure::Refused { path: path.to_owned(), reason: format!("it cannot be locked: {error}") })
            }
        }
    }
}

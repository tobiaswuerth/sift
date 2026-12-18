use std::fs::{File, OpenOptions};
use std::path::Path;

use crate::disk::created;
use crate::failure::Failure;

pub struct Lock {
    _held: File,
}

impl Lock {
    /// Holds the folder's `LOCK`: one process owns a store or a home.
    pub fn hold(folder: &Path) -> Result<Self, Failure> {
        Self::file(&folder.join("LOCK")).map_err(|failure| match failure {
            Failure::Owned(_) => Failure::Owned(folder.to_owned()),
            other => other,
        })
    }

    /// Holds a lock file of its own; `Owned` names the file while another process holds it.
    pub fn file(path: &Path) -> Result<Self, Failure> {
        let file = created(path, OpenOptions::new().write(true).create(true).truncate(false))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _held: file }),
            Err(_) => Err(Failure::Owned(path.to_owned())),
        }
    }
}

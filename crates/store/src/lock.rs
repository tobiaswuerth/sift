use std::fs::{File, OpenOptions};
use std::path::Path;

use crate::disk::created;
use crate::failure::Failure;

pub struct Lock {
    _held: File,
}

impl Lock {
    pub fn hold(folder: &Path) -> Result<Self, Failure> {
        let path = folder.join("LOCK");
        let file = created(&path, OpenOptions::new().write(true).create(true).truncate(false))?;
        match file.try_lock() {
            Ok(()) => Ok(Self { _held: file }),
            Err(_) => Err(Failure::Owned(folder.to_owned())),
        }
    }
}

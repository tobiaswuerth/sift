use std::path::PathBuf;

use sift_core::num::{far, wide};
use sift_core::time::Deadline;

use crate::container::Packer;
use crate::failure::Failure;
use crate::files::{Draft, Files};
use crate::publish::cleared;

const HELD: usize = 16 << 20;

#[must_use]
pub fn peak(bytes: u64) -> u64 {
    if bytes < wide(HELD) { bytes } else { bytes.saturating_mul(2) }
}
const POUR_STEP: u64 = 4 << 20;
const GIVEN_UP: &str = "an earlier write to this file failed, so what it holds is not whole: write the file anew";

pub struct Spool<'a> {
    files: &'a dyn Files,
    path: PathBuf,
    held: Vec<u8>,
    spilled: Option<Box<dyn Draft>>,
    on_disk: bool,
    written: u64,
}

impl<'a> Spool<'a> {
    #[must_use]
    pub fn new(files: &'a dyn Files, path: PathBuf) -> Self {
        Self { files, path, held: Vec::new(), spilled: None, on_disk: false, written: 0 }
    }

    pub fn append(&mut self, bytes: &[u8]) -> Result<(), Failure> {
        self.held.extend_from_slice(bytes);
        self.written = self.written.saturating_add(wide(bytes.len()));
        if self.held.len() >= HELD { self.spill() } else { Ok(()) }
    }

    pub(crate) fn refused(&self, reason: &str) -> Failure {
        Failure::Refused { path: self.path.clone(), reason: reason.to_owned() }
    }

    #[must_use]
    pub const fn written(&self) -> u64 {
        self.written
    }

    pub fn spill(&mut self) -> Result<(), Failure> {
        let mut draft = match self.spilled.take() {
            Some(draft) => draft,
            None if self.on_disk => {
                return Err(self.refused(GIVEN_UP));
            }
            None => self.files.create(&self.path)?,
        };
        self.on_disk = true;
        draft.append(&self.held)?;
        self.spilled = Some(draft);
        self.held.clear();
        Ok(())
    }

    pub fn pour(mut self, packer: &mut Packer, deadline: Deadline) -> Result<(), Failure> {
        if self.spilled.is_none() && !self.on_disk {
            return packer.write(&self.held);
        }
        self.spill()?;
        self.spilled = None;
        let mut from = 0;
        while from < self.written {
            let length = self.written.saturating_sub(from).min(POUR_STEP);
            packer.write(&self.files.read(&self.path, from, length, deadline)?)?;
            from = from.saturating_add(length);
        }
        self.on_disk = false;
        cleared(self.files, &self.path).map(drop)
    }

    pub fn spooled(mut self) -> Result<Spooled<'a>, Failure> {
        if self.on_disk {
            self.spill()?;
            self.spilled = None;
        }
        Ok(Spooled { spool: self })
    }
}

pub struct Spooled<'a> {
    spool: Spool<'a>,
}

impl Spooled<'_> {
    #[must_use]
    pub const fn length(&self) -> u64 {
        self.spool.written
    }

    pub fn read(&self, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        let spool = &self.spool;
        if spool.on_disk {
            return spool.files.read(&spool.path, from, length, deadline);
        }
        let held = spool.held.get(far(from)..far(from.saturating_add(length)));
        held.map(<[u8]>::to_vec).ok_or_else(|| Failure::Damaged(spool.path.clone()))
    }

    pub fn close(mut self) -> Result<(), Failure> {
        let spool = &mut self.spool;
        if std::mem::take(&mut spool.on_disk) { cleared(spool.files, &spool.path).map(drop) } else { Ok(()) }
    }
}

impl Drop for Spool<'_> {
    fn drop(&mut self) {
        self.spilled = None;
        if self.on_disk {
            self.files.remove(&self.path).ok();
        }
    }
}

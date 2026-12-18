use std::path::PathBuf;

use sift_core::num::wide;
use sift_core::time::Deadline;

use crate::container::Packer;
use crate::failure::Failure;
use crate::files::{Draft, Files};

const HELD: usize = 16 << 20;
const POUR_STEP: u64 = 4 << 20;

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
        self.written += wide(bytes.len());
        if self.held.len() >= HELD { self.spill() } else { Ok(()) }
    }

    #[must_use]
    pub const fn written(&self) -> u64 {
        self.written
    }

    fn spill(&mut self) -> Result<(), Failure> {
        if self.spilled.is_none() {
            self.spilled = Some(self.files.create(&self.path)?);
            self.on_disk = true;
        }
        if let Some(draft) = self.spilled.as_mut() {
            draft.append(&self.held)?;
        }
        self.held.clear();
        Ok(())
    }

    pub fn pour(mut self, packer: &mut Packer, deadline: Deadline) -> Result<(), Failure> {
        if self.spilled.is_none() {
            return packer.write(&self.held);
        }
        self.spill()?;
        drop(self.spilled.take());
        let mut from = 0;
        while from < self.written {
            let length = (self.written - from).min(POUR_STEP);
            packer.write(&self.files.read(&self.path, from, length, deadline)?)?;
            from += length;
        }
        self.on_disk = false;
        self.files.remove(&self.path)
    }
}

impl Drop for Spool<'_> {
    fn drop(&mut self) {
        drop(self.spilled.take());
        if self.on_disk {
            self.files.remove(&self.path).ok();
        }
    }
}

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::checksum;
use sift_proto::message::SkippedFile;
use sift_proto::readout::Readout;

use crate::fault::ConvertFault;
use crate::role::{Allotment, Converter, ConverterKind};

pub struct Chooser {
    inner: Arc<dyn Converter>,
    unread: BTreeSet<String>,
}

impl Chooser {
    #[must_use]
    pub const fn new(inner: Arc<dyn Converter>, unread: BTreeSet<String>) -> Self {
        Self { inner, unread }
    }

    fn unread(&self, name: &str) -> bool {
        self.inner.kind(name).is_some_and(|kind| self.unread.contains(&kind.name))
    }

    fn left_out(&self, name: &str) -> bool {
        let folders = name.match_indices('/').filter_map(|(end, _)| name.get(..end));
        let holder =
            |part: &str| self.inner.kind(part).is_some_and(|kind| kind.nests && self.unread.contains(&kind.name));
        folders.into_iter().any(holder) || self.unread(name)
    }

    fn chosen(&self, readouts: Vec<Readout>) -> Vec<Readout> {
        readouts.into_iter().filter(|readout| !self.left_out(&readout.name)).collect()
    }
}

impl Converter for Chooser {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        let kind = self.inner.kind(name).filter(|kind| !self.unread.contains(&kind.name))?;
        if !kind.nests || self.unread.is_empty() {
            return Some(kind);
        }
        let left: Vec<&str> = self.unread.iter().map(String::as_str).collect();
        let version = checksum(format!("{} without {}", kind.version, left.join(",")).as_bytes());
        Some(ConverterKind { version, ..kind })
    }

    fn allotment(&self) -> Allotment {
        self.inner.allotment()
    }

    fn convert(&self, name: &str, bytes: Vec<u8>, skipped: &[SkippedFile]) -> Result<Vec<Readout>, ConvertFault> {
        self.inner.convert(name, bytes, skipped).map(|readouts| self.chosen(readouts))
    }

    fn convert_file(
        &self,
        name: &str,
        file: &Path,
        size: u64,
        skipped: &[SkippedFile],
    ) -> Result<Vec<Readout>, ConvertFault> {
        self.inner.convert_file(name, file, size, skipped).map(|readouts| self.chosen(readouts))
    }

    fn broken(&self) -> Option<ConvertFault> {
        self.inner.broken()
    }
}

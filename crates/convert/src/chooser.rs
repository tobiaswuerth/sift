use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::hash::checksum;
use sift_proto::converting::Sent;

use crate::fault::ConvertFault;
use crate::role::{Allotment, Converter, ConverterKind, TurnEnd};
use crate::unfolding::{Unfolding, leave_unread};

pub struct Chooser {
    inner: Arc<dyn Converter>,
    unread: BTreeSet<String>,
}

impl Chooser {
    #[must_use]
    pub const fn new(inner: Arc<dyn Converter>, unread: BTreeSet<String>) -> Self {
        Self { inner, unread }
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

    fn drawing(&self) -> u64 {
        self.inner.drawing()
    }

    fn convert(&self, name: &str, sent: &Sent, unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        leave_unread(unfolding, &self.unread);
        self.inner.convert(name, sent, unfolding)
    }

    fn broken(&self) -> Option<ConvertFault> {
        self.inner.broken()
    }
}

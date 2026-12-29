use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_store::failure::Failure;

use crate::report::Shortfall;

const MARGIN_DIVISOR: u64 = 10;

#[derive(Default)]
pub(crate) struct DiskLedger {
    promised: Arc<Mutex<u64>>,
}

pub(crate) struct DiskPromise {
    promised: Arc<Mutex<u64>>,
    bytes: u64,
}

pub(crate) enum SpaceGranted {
    Room(DiskPromise),
    Short(Shortfall),
}

impl Drop for DiskPromise {
    fn drop(&mut self) {
        let mut promised = locked(&self.promised);
        *promised = promised.saturating_sub(self.bytes);
    }
}

pub(crate) const fn with_margin(bytes: u64) -> u64 {
    bytes.saturating_add(bytes / MARGIN_DIVISOR)
}

impl DiskLedger {
    pub(crate) fn promised(&self) -> u64 {
        *locked(&self.promised)
    }

    pub(crate) fn grant(
        &self,
        bytes: u64,
        left_by_folds: impl FnOnce() -> Result<u64, Failure>,
    ) -> Result<SpaceGranted, Failure> {
        let mut promised = locked(&self.promised);
        let (free, needed) = (left_by_folds()?.saturating_sub(*promised), with_margin(bytes));
        if free <= needed {
            return Ok(SpaceGranted::Short(Shortfall { free, needed }));
        }
        *promised = promised.saturating_add(bytes);
        drop(promised);
        Ok(SpaceGranted::Room(DiskPromise { promised: Arc::clone(&self.promised), bytes }))
    }
}

use std::sync::Arc;

use sift_model::rung::roomy;

use super::FreeMemory;

#[derive(Clone)]
pub struct GpuRoom {
    pub free: FreeMemory,
    pub spared: u64,
}

#[derive(Clone, Copy)]
pub(super) struct RoomFound {
    pub(super) free: u64,
    pub(super) beside: u64,
}

impl GpuRoom {
    #[must_use]
    pub fn beside(&self, more: u64) -> Self {
        Self { free: Arc::clone(&self.free), spared: self.spared.saturating_add(more) }
    }

    pub(super) fn found(&self) -> Option<RoomFound> {
        let free = (self.free)()?;
        Some(RoomFound { free, beside: free.saturating_sub(self.spared) })
    }
}

impl RoomFound {
    pub(super) fn crowded(self, needs: u64) -> bool {
        roomy(needs, self.free).is_ok() && roomy(needs, self.beside).is_err()
    }
}

use std::sync::Arc;
use std::time::Duration;

use sift_convert::Converter;
use sift_core::passages::Policy;

#[derive(Clone)]
pub struct Plan {
    pub policy: Policy,
    pub segment_rows: usize,
    pub every: Duration,
    pub rooms: [u64; 6],
    pub source: String,
    pub converter: Option<Arc<dyn Converter>>,
}

pub(crate) const MOST_FOLDS: u64 = 2;

pub const ROOMS: [u64; 6] = [1 << 12, 1 << 8, 1 << 16, 256 << 20, 512 << 20, MOST_FOLDS];

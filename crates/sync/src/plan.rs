use std::sync::Arc;
use std::time::Duration;

use sift_convert::Converter;
use sift_core::passages::Policy;

use crate::promise::Promised;

#[derive(Clone)]
pub struct Plan {
    pub policy: Policy,
    pub segment_rows: usize,
    pub segment_bytes: u64,
    pub every: Duration,
    pub rooms: [u64; WORD_COUNT],
    pub source: String,
    pub converter: Option<Arc<dyn Converter>>,
    pub encoder: Option<Arc<dyn Promised>>,
    pub dimensions: Option<u32>,
}

pub(crate) const MOST_FOLDS: u64 = 2;
pub(crate) const MOST_LIVE: usize = 64;
pub(crate) const SWELL_FROM: usize = MOST_LIVE / 2;
pub(crate) const SWELL_MORE_FROM: usize = MOST_LIVE / 4 * 3;
pub(crate) const WORD_COUNT: usize = 6;

pub const SEGMENT_BYTES: u64 = 128 << 20;
pub const ROOMS: [u64; WORD_COUNT] = [1 << 12, 1 << 8, 1 << 16, 256 << 20, 512 << 20, MOST_FOLDS];

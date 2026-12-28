use std::sync::Arc;
use std::time::Duration;

use sift_convert::{ConvertFault, Converter, PageDrawer};
use sift_core::hash::ContentHash;
use sift_core::passages::Policy;
use sift_encode::Encoder;
use sift_encode::paging::PageLooker;

use crate::lent::{Lent, Recall};

#[derive(Clone)]
pub struct Plan {
    pub policy: Policy,
    pub segment_rows: usize,
    pub segment_bytes: u64,
    pub every: Duration,
    pub rooms: [u64; WORD_COUNT],
    pub source: String,
    pub converter: Option<Arc<dyn Converter>>,
    pub encoder: Option<Lent<dyn Encoder>>,
    pub dimensions: Option<u32>,
}

pub type OpenDrawer = dyn Fn() -> Result<Box<dyn PageDrawer>, ConvertFault> + Send + Sync;

#[derive(Clone)]
pub struct Drawers {
    pub open: Arc<OpenDrawer>,
    pub count: usize,
    pub version: u64,
}

#[derive(Clone)]
pub struct ReadingPlan {
    pub looker: Arc<PageLooker>,
    pub model: ContentHash,
    pub longest: u16,
    pub recall: Arc<Recall>,
    pub drawers: Drawers,
}

const QUEUED_FOLDS: u64 = 2;
pub(crate) const STEADY_FOLDS: usize = 2;
pub(crate) const MOST_FOLDS: usize = 6;
pub(crate) const THREADS_A_FOLD: usize = 4;
pub(crate) const MOST_LIVE: usize = 64;
pub(crate) const SWELL_FROM: usize = MOST_LIVE / 2;
pub(crate) const SWELL_MORE_FROM: usize = MOST_LIVE / 4 * 3;
pub(crate) const WORD_COUNT: usize = 6;

pub const SEGMENT_BYTES: u64 = 128 << 20;
pub const ROOMS: [u64; WORD_COUNT] = [1 << 12, 1 << 8, 1 << 16, 256 << 20, 512 << 20, QUEUED_FOLDS];

use std::path::{Path, PathBuf};

use sift_core::num::{far, thin};
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::engines::recorded;
use crate::rung::{CountsAsked, counts, noted};
use crate::unfit::Unfit;

pub const TRIAL_RECORD: &str = "trial.json";
const MOST_MEBIBYTES: u64 = 1 << 20;
const MOST_SPEED: u64 = 1 << 31;
const TRIAL_COUNTS: CountsAsked<'static> = CountsAsked {
    place: "what it was measured at",
    keys: ["mebibytes", "tokens_a_second"],
    most: [MOST_MEBIBYTES, MOST_SPEED],
};
const MEBIBYTE: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineTrial {
    pub mebibytes: u32,
    pub tokens_a_second: u32,
}

impl EngineTrial {
    #[must_use]
    pub fn measured(held: u64, tokens_a_second: u32) -> Self {
        let mebibytes = thin(far(held.div_ceil(MEBIBYTE))).max(1);
        Self { mebibytes, tokens_a_second: tokens_a_second.max(1) }
    }

    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        counts(bytes, &TRIAL_COUNTS).map(|[mebibytes, tokens_a_second]| Self { mebibytes, tokens_a_second })
    }

    pub fn beside(files: &dyn Files, context: &Path, deadline: Deadline) -> Result<Option<Self>, Unfit> {
        noted(files, &context.with_file_name(TRIAL_RECORD), deadline)?.map(|bytes| Self::read(&bytes)).transpose()
    }

    #[must_use]
    pub fn needs(self) -> u64 {
        u64::from(self.mebibytes).saturating_mul(MEBIBYTE)
    }

    #[must_use]
    pub fn written(self) -> String {
        format!("{{\"mebibytes\":{},\"tokens_a_second\":{}}}", self.mebibytes, self.tokens_a_second)
    }
}

pub fn untried(files: &dyn Files, package: &Path, device: &str) -> Result<Vec<PathBuf>, Failure> {
    let mut lacking = Vec::new();
    for set in recorded(files, package, device)? {
        if !files.list(&set)?.iter().any(|name| name == TRIAL_RECORD) {
            lacking.push(set);
        }
    }
    Ok(lacking)
}

use std::path::Path;

use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::formula::{Purpose, RANKING_ROWS};
use crate::json;
use crate::reading::within;
use crate::unfit::Unfit;

pub const ENGINE_RECORD: &str = "engine.json";
const EMBEDDING_USUAL: u32 = 32;
const RANKING_USUAL: u32 = 20;
pub const EMBEDDING_RUNGS: [u32; 4] = [4, 8, 16, EMBEDDING_USUAL];
pub const RANKING_RUNGS: [u32; 2] = [RANKING_USUAL, RANKING_ROWS];
const RUNG_KEYS: [&str; 2] = ["rows", "tokens"];
const RECORD_PLACE: &str = "its size";
const MOST_RUNG_ROWS: u64 = 1 << 10;
const MOST_RUNG_TOKENS: u64 = 1 << 16;
const MOST_RECORD_BYTES: u64 = 1 << 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rung {
    pub rows: u32,
    pub tokens: u32,
}

#[must_use]
pub const fn rungs(kind: Purpose) -> &'static [u32] {
    match kind {
        Purpose::Embedding => &EMBEDDING_RUNGS,
        Purpose::Ranking => &RANKING_RUNGS,
    }
}

#[must_use]
pub const fn usual(kind: Purpose) -> u32 {
    match kind {
        Purpose::Embedding => EMBEDDING_USUAL,
        Purpose::Ranking => RANKING_USUAL,
    }
}

impl Rung {
    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let parsed = json::parsed(bytes, Unfit::Record)?;
        let map = json::object(&parsed, RECORD_PLACE, &RUNG_KEYS, Unfit::Record)?;
        let rows = json::bounded(map, "rows", MOST_RUNG_ROWS, Unfit::Record)?;
        let tokens = json::bounded(map, "tokens", MOST_RUNG_TOKENS, Unfit::Record)?;
        Ok(Self { rows, tokens })
    }

    pub fn beside(files: &dyn Files, context: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let record = context.with_file_name(ENGINE_RECORD);
        match within(files, &record, MOST_RECORD_BYTES, deadline) {
            Ok(Some(bytes)) => Self::read(&bytes),
            Ok(None) => Err(Unfit::Record(format!("is larger than {MOST_RECORD_BYTES} bytes"))),
            Err(Failure::Missing(_)) => Err(Unfit::Record(String::from("is missing"))),
            Err(failure) => Err(Unfit::Unreadable(failure)),
        }
    }

    #[must_use]
    pub fn folder(self) -> String {
        format!("{}x{}", self.rows, self.tokens)
    }

    #[must_use]
    pub fn written(self) -> String {
        format!("{{\"rows\":{},\"tokens\":{}}}", self.rows, self.tokens)
    }
}

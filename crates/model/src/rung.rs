use std::path::Path;

use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::formula::{Purpose, RANKING_ROWS};
use crate::gpu::Misfit;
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
pub(crate) const WORKER_MEMORY: u64 = 1 << 29;
const LEFT_FREE: u64 = 1 << 30;
const EMBEDDING_MEMORY: EngineMemory = EngineMemory { empty: 700_000_000, a_token: 29_000 };
const RANKING_MEMORY: EngineMemory = EngineMemory { empty: 670_000_000, a_token: 12_600 };

pub(crate) struct EngineMemory {
    empty: u64,
    pub(crate) a_token: u64,
}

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

pub(crate) const fn memory(kind: Purpose) -> EngineMemory {
    match kind {
        Purpose::Embedding => EMBEDDING_MEMORY,
        Purpose::Ranking => RANKING_MEMORY,
    }
}

pub(crate) struct CountsAsked<'a> {
    pub(crate) place: &'a str,
    pub(crate) keys: [&'a str; 2],
    pub(crate) most: [u64; 2],
}

pub(crate) fn counts(bytes: &[u8], asked: &CountsAsked<'_>) -> Result<[u32; 2], Unfit> {
    let parsed = json::parsed(bytes, Unfit::Record)?;
    let map = json::object(&parsed, asked.place, &asked.keys, Unfit::Record)?;
    let ([first, second], [most, other]) = (asked.keys, asked.most);
    Ok([json::bounded(map, first, most, Unfit::Record)?, json::bounded(map, second, other, Unfit::Record)?])
}

pub(crate) fn noted(files: &dyn Files, record: &Path, deadline: Deadline) -> Result<Option<Vec<u8>>, Unfit> {
    match within(files, record, MOST_RECORD_BYTES, deadline) {
        Ok(Some(bytes)) => Ok(Some(bytes)),
        Ok(None) => Err(Unfit::Record(format!("is larger than {MOST_RECORD_BYTES} bytes"))),
        Err(Failure::Missing(_)) => Ok(None),
        Err(failure) => Err(Unfit::Unreadable(failure)),
    }
}

pub const fn roomy(needs: u64, free: u64) -> Result<(), Misfit> {
    if needs.saturating_add(LEFT_FREE) > free { Err(Misfit::Room { free, needs, beside: LEFT_FREE }) } else { Ok(()) }
}

impl Rung {
    #[must_use]
    pub const fn turn(self, kind: Purpose) -> u32 {
        match usual(kind).checked_sub(self.rows) {
            Some(fewer) => fewer,
            None => self.rows,
        }
    }

    #[must_use]
    pub fn needs(self, kind: Purpose) -> u64 {
        let EngineMemory { empty, a_token } = memory(kind);
        let area = u64::from(self.rows).saturating_mul(u64::from(self.tokens));
        area.saturating_mul(a_token).saturating_add(empty).saturating_add(WORKER_MEMORY)
    }

    pub fn fits(self, kind: Purpose, free: u64) -> Result<(), Misfit> {
        roomy(self.needs(kind), free)
    }

    pub fn read(bytes: &[u8]) -> Result<Self, Unfit> {
        let most = [MOST_RUNG_ROWS, MOST_RUNG_TOKENS];
        let [rows, tokens] = counts(bytes, &CountsAsked { place: RECORD_PLACE, keys: RUNG_KEYS, most })?;
        Ok(Self { rows, tokens })
    }

    pub fn beside(files: &dyn Files, context: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let noted = noted(files, &context.with_file_name(ENGINE_RECORD), deadline)?;
        Self::read(&noted.ok_or_else(|| Unfit::Record(String::from("is missing")))?)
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

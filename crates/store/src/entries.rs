use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::container::{Packed, Tagged, packed};
use crate::manifest::content;
use crate::sieve::Sieve;

const PATHS_BLOCK: usize = 128;
const HASHED: usize = 256;
pub(crate) const COUNTS: &str = "counts";
pub(crate) const ROWS: &str = "rows";
pub(crate) const BLOCKS: &str = "blocks";
pub(crate) const CONTENTS: &str = "contents";
pub(crate) const CONTENT_BLOCKS: &str = "content-blocks";
pub(crate) const PATHS: &str = "paths";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub changed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Held { size: u64, changed: u64, content: Option<ContentHash> },
    Failed { size: u64, changed: u64, reason: String },
    Gone,
}

impl State {
    #[must_use]
    pub const fn stamp(&self) -> Option<Stamp> {
        match self {
            Self::Held { size, changed, .. } | Self::Failed { size, changed, .. } => {
                Some(Stamp { size: *size, changed: *changed })
            }
            Self::Gone => None,
        }
    }

    #[must_use]
    pub const fn content(&self) -> Option<&ContentHash> {
        match self {
            Self::Held { content, .. } => content.as_ref(),
            Self::Failed { .. } | Self::Gone => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub state: State,
}

#[must_use]
pub fn encode(entries: &[Entry]) -> Packed {
    let (mut rows, mut blocks, mut pairs) = (Writer::default(), Writer::default(), Vec::new());
    blocks.number(wide(entries.len().div_ceil(PATHS_BLOCK)));
    for (number, group) in entries.chunks(PATHS_BLOCK).enumerate() {
        let start = rows.written();
        for entry in group {
            row(&mut rows, entry);
        }
        blocks.text(group.first().map_or("", |entry| entry.path.as_str()));
        blocks.number(start);
        blocks.number(rows.written().saturating_sub(start));
        blocks.number(wide(number.saturating_mul(PATHS_BLOCK)));
    }
    for (ordinal, entry) in entries.iter().enumerate() {
        pairs.extend(entry.state.content().map(|content| (*content, wide(ordinal))));
    }
    pairs.sort_unstable();
    let (mut contents, mut heads) = (Writer::default(), Writer::default());
    heads.number(wide(pairs.len().div_ceil(HASHED)));
    for group in pairs.chunks(HASHED) {
        let start = contents.written();
        for (content, ordinal) in group {
            contents.raw(content.bytes());
            contents.number(*ordinal);
        }
        heads.raw(group.first().map_or(&[0; 32], |(content, _)| content.bytes()));
        heads.number(start);
        heads.number(contents.written().saturating_sub(start));
    }
    let mut counts = Writer::default();
    counts.number(wide(entries.len()));
    packed(&[
        Tagged { tag: COUNTS, bytes: &counts.finish() },
        Tagged { tag: ROWS, bytes: &rows.finish() },
        Tagged { tag: BLOCKS, bytes: &blocks.finish() },
        Tagged { tag: CONTENTS, bytes: &contents.finish() },
        Tagged { tag: CONTENT_BLOCKS, bytes: &heads.finish() },
        Tagged { tag: PATHS, bytes: &Sieve::built(entries.iter().map(|entry| entry.path.as_str())) },
    ])
}

fn row(writer: &mut Writer, entry: &Entry) {
    writer.text(&entry.path);
    match &entry.state {
        State::Gone => writer.byte(0),
        State::Held { size, changed, content } => {
            writer.byte(if content.is_some() { 1 } else { 2 });
            writer.number(*size);
            writer.number(*changed);
            writer.raw(content.as_ref().map_or(&[][..], |content| content.bytes().as_slice()));
        }
        State::Failed { size, changed, reason } => {
            writer.byte(3);
            writer.number(*size);
            writer.number(*changed);
            writer.text(reason);
        }
    }
}

pub(crate) fn state(reader: &mut Reader<'_>) -> Result<State, Damaged> {
    let kind = reader.byte()?;
    if kind == 0 {
        return Ok(State::Gone);
    }
    let (size, changed) = (reader.number()?, reader.number()?);
    match kind {
        1 => Ok(State::Held { size, changed, content: Some(content(reader.raw(32)?)?) }),
        2 => Ok(State::Held { size, changed, content: None }),
        3 => Ok(State::Failed { size, changed, reason: reader.text()?.to_owned() }),
        _ => Err(Damaged),
    }
}

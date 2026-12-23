use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::manifest::{Conversion, content};

pub(crate) const PATHS_BLOCK: usize = 128;
pub(crate) const HASHED: usize = 256;
pub(crate) const COUNTS: &str = "counts";
pub(crate) const ROWS: &str = "rows";
pub(crate) const BLOCKS: &str = "blocks";
pub(crate) const CONTENTS: &str = "contents";
pub(crate) const CONTENT_BLOCKS: &str = "content-blocks";
pub(crate) const PATHS: &str = "paths";
const UNTRIED: u8 = 0;
const TRIED: u8 = 1;
const UNLIMITED: u8 = 0;
const LIMITED: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub size: u64,
    pub changed: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trial {
    pub converter: Conversion,
    pub memory: Option<u64>,
    pub millis: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Held { size: u64, changed: u64, content: Option<ContentHash> },
    Unfolded { size: u64, changed: u64, content: ContentHash, converter: Conversion },
    Failed { size: u64, changed: u64, reason: String, trial: Option<Trial> },
    Gone,
}

impl State {
    #[must_use]
    pub const fn stamp(&self) -> Option<Stamp> {
        match self {
            Self::Held { size, changed, .. }
            | Self::Unfolded { size, changed, .. }
            | Self::Failed { size, changed, .. } => Some(Stamp { size: *size, changed: *changed }),
            Self::Gone => None,
        }
    }

    #[must_use]
    pub fn stamped(self, stamp: Stamp) -> Self {
        let Stamp { size, changed } = stamp;
        match self {
            Self::Held { content, .. } => Self::Held { size, changed, content },
            Self::Unfolded { content, converter, .. } => Self::Unfolded { size, changed, content, converter },
            Self::Failed { reason, trial, .. } => Self::Failed { size, changed, reason, trial },
            Self::Gone => Self::Gone,
        }
    }

    #[must_use]
    pub const fn content(&self) -> Option<&ContentHash> {
        match self {
            Self::Held { content, .. } => content.as_ref(),
            Self::Unfolded { content, .. } => Some(content),
            Self::Failed { .. } | Self::Gone => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub path: String,
    pub state: State,
}

#[derive(Clone, Copy)]
pub(crate) struct Holding {
    pub(crate) content: ContentHash,
    pub(crate) ordinal: u64,
}

pub(crate) struct Blocked {
    pub(crate) bytes: Vec<u8>,
    pub(crate) head: Vec<u8>,
}

pub(crate) fn counted(records: u64, block: usize) -> Vec<u8> {
    let mut count = Writer::default();
    count.number(records.div_ceil(wide(block)));
    count.finish()
}

pub(crate) fn order(holdings: &mut [Holding]) {
    holdings.sort_unstable_by_key(|holding| (holding.content, holding.ordinal));
}

pub(crate) fn rows_block(group: &[Entry], start: u64, ordinal: u64) -> Blocked {
    let (mut rows, mut head) = (Writer::default(), Writer::default());
    for entry in group {
        row(&mut rows, entry);
    }
    head.text(group.first().map_or("", |entry| entry.path.as_str()));
    head.number(start);
    head.number(rows.written());
    head.number(ordinal);
    Blocked { bytes: rows.finish(), head: head.finish() }
}

pub(crate) fn contents_block(group: &[Holding], start: u64) -> Blocked {
    let (mut contents, mut head) = (Writer::default(), Writer::default());
    for holding in group {
        contents.raw(holding.content.bytes());
        contents.number(holding.ordinal);
    }
    head.raw(group.first().map_or(&[0; 32], |holding| holding.content.bytes()));
    head.number(start);
    head.number(contents.written());
    Blocked { bytes: contents.finish(), head: head.finish() }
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
        State::Unfolded { size, changed, content, converter } => {
            writer.byte(4);
            writer.number(*size);
            writer.number(*changed);
            writer.raw(content.bytes());
            write_conversion(writer, converter);
        }
        State::Failed { size, changed, reason, trial } => {
            writer.byte(3);
            writer.number(*size);
            writer.number(*changed);
            writer.text(reason);
            write_trial(writer, trial.as_ref());
        }
    }
}

fn write_trial(writer: &mut Writer, trial: Option<&Trial>) {
    let Some(Trial { converter, memory, millis }) = trial else { return writer.byte(UNTRIED) };
    writer.byte(TRIED);
    write_conversion(writer, converter);
    write_limit(writer, *memory);
    write_limit(writer, *millis);
}

fn write_conversion(writer: &mut Writer, converter: &Conversion) {
    writer.text(&converter.name);
    writer.number(converter.version);
}

fn read_conversion(reader: &mut Reader<'_>) -> Result<Conversion, Damaged> {
    Ok(Conversion { name: reader.text()?.to_owned(), version: reader.number()? })
}

fn write_limit(writer: &mut Writer, limit: Option<u64>) {
    let Some(limit) = limit else { return writer.byte(UNLIMITED) };
    writer.byte(LIMITED);
    writer.number(limit);
}

fn read_trial(reader: &mut Reader<'_>) -> Result<Option<Trial>, Damaged> {
    match reader.byte()? {
        UNTRIED => Ok(None),
        TRIED => {
            let converter = read_conversion(reader)?;
            Ok(Some(Trial { converter, memory: read_limit(reader)?, millis: read_limit(reader)? }))
        }
        _ => Err(Damaged),
    }
}

fn read_limit(reader: &mut Reader<'_>) -> Result<Option<u64>, Damaged> {
    match reader.byte()? {
        UNLIMITED => Ok(None),
        LIMITED => reader.number().map(Some),
        _ => Err(Damaged),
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
        3 => Ok(State::Failed { size, changed, reason: reader.text()?.to_owned(), trial: read_trial(reader)? }),
        4 => {
            let content = content(reader.raw(32)?)?;
            Ok(State::Unfolded { size, changed, content, converter: read_conversion(reader)? })
        }
        _ => Err(Damaged),
    }
}

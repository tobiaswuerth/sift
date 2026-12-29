use std::ops::Range;

use sift_core::hash::ContentHash;
use sift_core::page::PageEnd;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::hashed::HeadedRows;
use crate::manifest::read_hash;
use crate::stack::Sortable;
use crate::table::{KeyCoded, Rowed};

const STEP_OUTLINE: u8 = 0;
const STEP_REGION: u8 = 1;
const STEP_PICTURE: u8 = 2;
const STEP_READ: u8 = 0;
const STEP_REFUSED: u8 = 1;
const STEP_OUTLINED: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReadingStep {
    Outline,
    Region(u32),
    Picture(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PictureAsked {
    pub picture: ContentHash,
    pub readers: ContentHash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ReadingKey {
    pub asked: PictureAsked,
    pub step: ReadingStep,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadingOutcome {
    Read { end: PageEnd },
    Outlined { owed: u32 },
    Refused { reason: String },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PictureReading {
    pub key: ReadingKey,
    pub outcome: ReadingOutcome,
    pub packed: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepRead {
    pub step: ReadingStep,
    pub outcome: ReadingOutcome,
}

pub(crate) struct ReadingRow {
    pub(crate) key: ReadingKey,
    pub(crate) outcome: ReadingOutcome,
    pub(crate) packed: Range<u64>,
}

fn write_step(writer: &mut Writer, step: ReadingStep) {
    match step {
        ReadingStep::Outline => writer.byte(STEP_OUTLINE),
        ReadingStep::Region(number) => {
            writer.byte(STEP_REGION);
            writer.number(u64::from(number));
        }
        ReadingStep::Picture(number) => {
            writer.byte(STEP_PICTURE);
            writer.number(u64::from(number));
        }
    }
}

fn read_step(reader: &mut Reader<'_>) -> Result<ReadingStep, Damaged> {
    match reader.byte()? {
        STEP_OUTLINE => Ok(ReadingStep::Outline),
        STEP_REGION => reader.small().map(ReadingStep::Region),
        STEP_PICTURE => reader.small().map(ReadingStep::Picture),
        _ => Err(Damaged),
    }
}

impl KeyCoded for ReadingKey {
    fn write_key(&self, writer: &mut Writer) {
        writer.raw(self.asked.picture.bytes());
        writer.raw(self.asked.readers.bytes());
        write_step(writer, self.step);
    }

    fn read_key(reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let asked = PictureAsked { picture: read_hash(reader)?, readers: read_hash(reader)? };
        Ok(Self { asked, step: read_step(reader)? })
    }
}

impl Sortable for ReadingRow {
    type Key = ReadingKey;

    fn key(&self) -> &ReadingKey {
        &self.key
    }
}

impl Rowed for ReadingRow {
    const SECTIONS: HeadedRows = HeadedRows { rows: "readings", heads: "reading-blocks" };

    fn write_rest(&self, writer: &mut Writer) {
        match &self.outcome {
            ReadingOutcome::Read { end } => {
                writer.byte(STEP_READ);
                writer.byte(end.tag());
            }
            ReadingOutcome::Outlined { owed } => {
                writer.byte(STEP_OUTLINED);
                writer.number(u64::from(*owed));
            }
            ReadingOutcome::Refused { reason } => {
                writer.byte(STEP_REFUSED);
                writer.text(reason);
            }
        }
        writer.number(self.packed.start);
        writer.number(self.packed.end);
    }

    fn read_rest(key: ReadingKey, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let outcome = match reader.byte()? {
            STEP_READ => ReadingOutcome::Read { end: PageEnd::of(reader.byte()?)? },
            STEP_OUTLINED => ReadingOutcome::Outlined { owed: reader.small()? },
            STEP_REFUSED => ReadingOutcome::Refused { reason: reader.text()?.to_owned() },
            _ => return Err(Damaged),
        };
        Ok(Self { key, outcome, packed: reader.number()?..reader.number()? })
    }
}

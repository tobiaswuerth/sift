use sift_core::time::Deadline;
use sift_core::wire::{Damaged, Reader, Writer};
use sift_core::word_places::WordPlace;
use sift_store::container::{Container, Grain, Packer};
use sift_store::failure::Failure;
use sift_store::spool::Spool;

use crate::rows::RANGE;
use crate::wording::{Flagged, ONE_WORD};

pub(crate) const WORD_PLACES: &str = "word-places";
pub(crate) const PLACE_HEADS: &str = "word-place-heads";
pub(crate) const POSTING_BYTES: u64 = 2;
pub(crate) const PLACE_HEAD_BYTES: u64 = 9;
const LOT_ENTRIES: u64 = 1 << RANGE.ilog2();
const JOINED_PLACE: u8 = 0;
const WITHOUT_PLACES: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PackedPlaces<'a> {
    packed: &'a [u8],
}

impl Default for PackedPlaces<'_> {
    fn default() -> Self {
        Self { packed: &[WITHOUT_PLACES] }
    }
}

impl<'a> PackedPlaces<'a> {
    pub(crate) fn taken(reader: &mut Reader<'a>) -> Result<Self, Damaged> {
        let before = reader.rest();
        unpack(reader, |_place| {})?;
        let length = before.len().checked_sub(reader.rest().len()).ok_or(Damaged)?;
        Ok(Self { packed: before.get(..length).ok_or(Damaged)? })
    }

    pub(crate) const fn bytes(self) -> &'a [u8] {
        self.packed
    }
}

pub(crate) fn pack(writer: &mut Writer, places: impl Iterator<Item = WordPlace>) {
    let mut rest = places.peekable();
    if rest.peek().is_none() {
        writer.byte(WITHOUT_PLACES);
    }
    let mut passed = 0_u64;
    while let Some(WordPlace { start, span }) = rest.next() {
        let reached = u64::from(start).saturating_add(1);
        let step = Flagged { value: reached.saturating_sub(passed), flag: rest.peek().is_none() };
        if span == ONE_WORD && step.value > 0 {
            step.write(writer);
        } else {
            writer.byte(JOINED_PLACE);
            step.write(writer);
            writer.number(u64::from(span));
        }
        passed = reached;
    }
}

pub(crate) fn unpack(reader: &mut Reader<'_>, mut visit: impl FnMut(WordPlace)) -> Result<(), Damaged> {
    if reader.rest().first() == Some(&WITHOUT_PLACES) {
        return reader.byte().map(drop);
    }
    let mut passed = 0_u64;
    loop {
        let plain = Flagged::read(reader)?;
        let joined = plain.value == 0;
        if joined && plain.flag {
            return Err(Damaged);
        }
        let step = if joined { Flagged::read(reader)? } else { plain };
        let span = if joined { reader.small()? } else { ONE_WORD };
        passed = passed.checked_add(step.value).ok_or(Damaged)?;
        let start = passed.checked_sub(1).ok_or(Damaged)?;
        visit(WordPlace { start: u32::try_from(start)?, span });
        if step.flag {
            return Ok(());
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PlaceHead {
    pub(crate) entry: u64,
    pub(crate) offset: u64,
}

impl PlaceHead {
    pub(crate) fn listed(bytes: &[u8], first: u64) -> Result<Vec<Self>, Damaged> {
        let numbered = (first..).zip(bytes.as_chunks::<9>().0);
        let read = numbered.map(|(number, [offset @ .., behind])| {
            let lot = number.checked_mul(LOT_ENTRIES).filter(|_| u64::from(*behind) < LOT_ENTRIES);
            let entry = lot.and_then(|lot| lot.checked_add(u64::from(*behind))).ok_or(Damaged)?;
            Ok(Self { entry, offset: u64::from_le_bytes(*offset) })
        });
        read.collect()
    }

    pub(crate) fn closing(container: &Container) -> Self {
        Self { entry: entries(container), offset: container.length(WORD_PLACES) }
    }
}

fn entries(container: &Container) -> u64 {
    container.length("hits") / POSTING_BYTES
}

pub(crate) const fn lot_of(entry: u64) -> u64 {
    entry / LOT_ENTRIES
}

pub(crate) fn fitting(container: &Container) -> bool {
    let entries = entries(container);
    let heads = lot_of(entries).checked_add(1).and_then(|count| count.checked_mul(PLACE_HEAD_BYTES));
    heads == Some(container.length(PLACE_HEADS)) && container.length(WORD_PLACES) >= entries
}

pub(crate) struct PlaceSections<'a> {
    pub(crate) places: Spool<'a>,
    pub(crate) heads: Spool<'a>,
}

impl PlaceSections<'_> {
    pub(crate) fn range(&mut self, entry: u64, packed: &[u8]) -> Result<(), Failure> {
        self.head(entry)?;
        self.places.append(packed)
    }

    fn head(&mut self, entry: u64) -> Result<(), Failure> {
        let due = (self.heads.written() / PLACE_HEAD_BYTES).saturating_mul(LOT_ENTRIES);
        let Some(behind) = entry.checked_sub(due) else { return Ok(()) };
        let mut head = Writer::default();
        head.long(self.places.written());
        head.byte(u8::try_from(behind).unwrap_or(u8::MAX));
        self.heads.append(&head.finish())
    }

    pub(crate) fn pour(mut self, entries: u64, packer: &mut Packer, deadline: Deadline) -> Result<(), Failure> {
        self.head(entries)?;
        packer.section_in(WORD_PLACES, Grain::Scattered)?;
        self.places.pour(packer, deadline)?;
        packer.section_in(PLACE_HEADS, Grain::Fine)?;
        self.heads.pour(packer, deadline)
    }
}

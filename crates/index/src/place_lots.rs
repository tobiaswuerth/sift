use std::collections::VecDeque;
use std::ops::Range;

use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::packed_places::{PLACE_HEAD_BYTES, PLACE_HEADS, PackedPlaces, PlaceHead, WORD_PLACES};

const LOTS_TOGETHER: u64 = 1 << 10;

pub(crate) struct PlaceLot {
    pub(crate) from: PlaceHead,
    pub(crate) to: PlaceHead,
}

impl PlaceLot {
    pub(crate) const fn length(&self) -> u64 {
        self.to.offset.saturating_sub(self.from.offset)
    }
}

pub(crate) struct PlaceReader<'a> {
    pub(crate) container: &'a Container,
    pub(crate) io: Io<'a>,
}

impl PlaceReader<'_> {
    fn stored(&self) -> u64 {
        self.container.length(PLACE_HEADS) / PLACE_HEAD_BYTES
    }

    fn heads(&self, numbers: Range<u64>) -> Result<Vec<PlaceHead>, Failure> {
        let stored = self.stored();
        let place = |number: u64| number.checked_mul(PLACE_HEAD_BYTES).ok_or_else(|| self.container.damaged());
        let bytes = place(numbers.start)?..place(numbers.end.min(stored))?;
        let read = self.container.read(self.io, PLACE_HEADS, bytes)?;
        let mut heads = PlaceHead::listed(&read, numbers.start).map_err(|Damaged| self.container.damaged())?;
        if numbers.end > stored {
            heads.push(PlaceHead::closing(self.container));
        }
        Ok(heads)
    }

    pub(crate) fn lots(&self, numbers: &[u64]) -> Result<Vec<PlaceLot>, Failure> {
        let mut lots: Vec<PlaceLot> = Vec::with_capacity(numbers.len());
        for run in numbers.chunk_by(|one, next| one.checked_add(1) == Some(*next)) {
            let Some((first, last)) = run.first().zip(run.last()) else { continue };
            let heads = self.heads(*first..last.saturating_add(2))?;
            lots.extend(heads.iter().zip(heads.iter().skip(1)).map(|(from, to)| PlaceLot { from: *from, to: *to }));
        }
        let rising = lots.is_sorted_by(|one, next| one.to.offset <= next.from.offset);
        if rising { Ok(lots) } else { Err(self.container.damaged()) }
    }

    pub(crate) fn walk(
        &self,
        lots: &[PlaceLot],
        read: &mut dyn FnMut(u64, &mut Reader<'_>) -> Result<(), Damaged>,
    ) -> Result<(), Failure> {
        let ranges: Vec<Range<u64>> = lots.iter().map(|lot| lot.from.offset..lot.to.offset).collect();
        let bytes = self.container.gathered(self.io, WORD_PLACES, &ranges)?;
        visit_lots(&bytes, lots, read).map_err(|Damaged| self.container.damaged())
    }
}

fn visit_lots(
    bytes: &[u8],
    lots: &[PlaceLot],
    read: &mut dyn FnMut(u64, &mut Reader<'_>) -> Result<(), Damaged>,
) -> Result<(), Damaged> {
    let mut rest = Reader::new(bytes);
    for PlaceLot { from, to } in lots {
        let length = to.offset.checked_sub(from.offset).ok_or(Damaged)?;
        let mut places = Reader::new(rest.raw(far(length))?);
        for entry in from.entry..to.entry {
            read(entry, &mut places)?;
        }
        if !places.is_empty() {
            return Err(Damaged);
        }
    }
    Ok(())
}

pub(crate) struct PlaceStream<'a> {
    container: &'a Container,
    lot: u64,
    ends: VecDeque<PlaceHead>,
    bytes: Vec<u8>,
    read: usize,
    reached: PlaceHead,
}

impl<'a> PlaceStream<'a> {
    pub(crate) fn begin(container: &'a Container) -> Self {
        Self { container, lot: 0, ends: VecDeque::new(), bytes: Vec::new(), read: 0, reached: PlaceHead::default() }
    }

    pub(crate) fn at(&mut self, io: Io<'_>, entry: u64) -> Result<PackedPlaces<'_>, Failure> {
        if self.ends.is_empty() {
            self.load(io)?;
        }
        let container = self.container;
        self.advance(entry).map_err(|Damaged| container.damaged())
    }

    fn load(&mut self, io: Io<'_>) -> Result<(), Failure> {
        let reader = PlaceReader { container: self.container, io };
        let end = self.lot.saturating_add(LOTS_TOGETHER).min(reader.stored());
        let lots = reader.lots(&(self.lot..end).collect::<Vec<u64>>())?;
        let edges = lots.first().zip(lots.last()).filter(|(first, _)| first.from == self.reached);
        let (first, last) = edges.ok_or_else(|| self.container.damaged())?;
        self.bytes = self.container.read(io, WORD_PLACES, first.from.offset..last.to.offset)?;
        self.ends = lots.iter().map(|lot| lot.to).collect();
        (self.lot, self.read) = (end, 0);
        Ok(())
    }

    fn advance(&mut self, entry: u64) -> Result<PackedPlaces<'_>, Damaged> {
        if entry != self.reached.entry {
            return Err(Damaged);
        }
        let mut rest = Reader::new(self.bytes.get(self.read..).unwrap_or_default());
        let places = PackedPlaces::taken(&mut rest)?;
        let length = places.bytes().len();
        self.read = self.read.checked_add(length).ok_or(Damaged)?;
        self.reached.entry = entry.checked_add(1).ok_or(Damaged)?;
        self.reached.offset = self.reached.offset.checked_add(wide(length)).ok_or(Damaged)?;
        let ended = self.ends.pop_front_if(|end| end.entry == self.reached.entry);
        if ended.is_none_or(|end| end == self.reached) { Ok(places) } else { Err(Damaged) }
    }
}

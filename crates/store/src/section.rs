use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::checksum;
use sift_core::num::{far, wide};
use sift_core::wire::Damaged;

use crate::cache::BlockKey;
use crate::failure::Failure;
use crate::files::Io;
use crate::swaths::{Swath, swaths};

pub const BLOCK: u64 = 64 << 10;
pub const FINE: u64 = 4 << 10;
const FINE_PER_BLOCK: u64 = BLOCK / FINE;
const LONGEST_SWATH: u64 = 8 << 20;
const COARSE: u8 = 0;
const FINE_KEPT: u8 = 1;
const FINE_SCATTERED: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grain {
    Coarse,
    Fine,
    Scattered,
}

impl Grain {
    const fn before(self, offset: u64) -> u64 {
        match self {
            Self::Coarse => offset / BLOCK,
            Self::Fine | Self::Scattered => offset / FINE,
        }
    }

    #[must_use]
    pub const fn block(self) -> u64 {
        match self {
            Self::Coarse => BLOCK,
            Self::Fine | Self::Scattered => FINE,
        }
    }

    pub(crate) const fn holding(self, length: u64) -> u64 {
        match self {
            Self::Coarse => length.div_ceil(BLOCK),
            Self::Fine | Self::Scattered => length.div_ceil(FINE),
        }
    }

    const fn ahead(self, blocks: u64) -> u64 {
        match self {
            Self::Coarse => blocks,
            Self::Fine | Self::Scattered => blocks.div_ceil(FINE_PER_BLOCK).saturating_mul(FINE_PER_BLOCK),
        }
    }

    const fn run(self) -> u64 {
        self.before(LONGEST_SWATH)
    }

    pub(crate) const fn tag(self) -> u8 {
        match self {
            Self::Coarse => COARSE,
            Self::Fine => FINE_KEPT,
            Self::Scattered => FINE_SCATTERED,
        }
    }

    pub(crate) const fn of(tag: u8) -> Result<Self, Damaged> {
        match tag {
            COARSE => Ok(Self::Coarse),
            FINE_KEPT => Ok(Self::Fine),
            FINE_SCATTERED => Ok(Self::Scattered),
            _ => Err(Damaged),
        }
    }
}

pub(crate) struct Held {
    pub(crate) tag: String,
    pub(crate) offset: u64,
    pub(crate) length: u64,
    pub(crate) grain: Grain,
    pub(crate) sums: Range<usize>,
}

impl Held {
    fn holds(&self, range: &Range<u64>) -> bool {
        (range.start..=self.length).contains(&range.end)
    }

    fn block_around(&self, range: &Range<u64>) -> Option<Range<u64>> {
        let blocks = self.grain.before(range.start)..self.grain.holding(range.end);
        let one = blocks.end.checked_sub(blocks.start) == Some(1);
        (one && self.holds(range) && self.grain != Grain::Scattered).then_some(blocks)
    }
}

pub struct Loan {
    bytes: Arc<[u8]>,
    start: u64,
    copied: u64,
}

impl Loan {
    #[must_use]
    pub fn get(&self, range: &Range<u64>) -> Option<&[u8]> {
        let from = range.start.checked_sub(self.start)?;
        let to = range.end.checked_sub(self.start)?;
        self.bytes.get(far(from)..far(to))
    }

    #[must_use]
    pub const fn copied(&self) -> u64 {
        self.copied
    }
}

pub(crate) struct SectionReader<'a> {
    pub(crate) io: Io<'a>,
    pub(crate) path: &'a Path,
    pub(crate) file: u64,
    pub(crate) section: &'a Held,
    pub(crate) sums: &'a [[u8; 8]],
}

impl SectionReader<'_> {
    fn damaged(&self) -> Failure {
        Failure::Damaged(self.path.to_owned())
    }

    pub(crate) fn gathered(&self, ranges: &[Range<u64>]) -> Result<Vec<u8>, Failure> {
        if !ranges.iter().all(|range| self.section.holds(range)) {
            return Err(self.damaged());
        }
        let length = ranges.iter().fold(0, |sum, range| range.end.saturating_sub(range.start).saturating_add(sum));
        let mut bytes = Vec::with_capacity(far(length));
        match self.section.grain {
            Grain::Coarse | Grain::Fine => {
                ranges.iter().try_for_each(|range| self.add_through_cache(range, &mut bytes))?;
            }
            Grain::Scattered => {
                let swaths = swaths(ranges, FINE, LONGEST_SWATH);
                swaths.iter().try_for_each(|swath| self.add_past_cache(swath, &mut bytes))?;
            }
        }
        Ok(bytes)
    }

    fn add_through_cache(&self, range: &Range<u64>, bytes: &mut Vec<u8>) -> Result<(), Failure> {
        let grain = self.section.grain;
        let first = grain.before(range.start);
        for (number, block) in (first..).zip(&self.cached(first..grain.holding(range.end))?) {
            let base = number.checked_mul(grain.block()).ok_or_else(|| self.damaged())?;
            let from = far(range.start.saturating_sub(base));
            let to = far(range.end.saturating_sub(base).min(grain.block()));
            bytes.extend_from_slice(block.get(from..to).ok_or_else(|| self.damaged())?);
        }
        Ok(())
    }

    fn add_past_cache(&self, swath: &Swath, bytes: &mut Vec<u8>) -> Result<(), Failure> {
        let grain = self.section.grain;
        let held = self.stretch(&swath.blocks)?;
        let base = swath.blocks.start.checked_mul(grain.block()).ok_or_else(|| self.damaged())?;
        let mut proven = swath.blocks.start;
        for piece in &swath.pieces {
            let from = proven.max(grain.before(piece.start));
            proven = proven.max(grain.holding(piece.end));
            let unproven = held.chunks(far(grain.block())).zip(swath.blocks.clone());
            let unproven = unproven.skip(far(from.saturating_sub(swath.blocks.start)));
            unproven.take_while(|(_, number)| *number < proven).try_for_each(|(block, at)| self.admit(at, block))?;
            let within = far(piece.start.saturating_sub(base))..far(piece.end.saturating_sub(base));
            bytes.extend_from_slice(held.get(within).ok_or_else(|| self.damaged())?);
        }
        Ok(())
    }

    fn cached(&self, numbers: Range<u64>) -> Result<Vec<Arc<[u8]>>, Failure> {
        let mut blocks = Vec::with_capacity(far(numbers.end.saturating_sub(numbers.start)));
        let (mut number, fetching) = (numbers.start, self.fetching(numbers.end));
        while number < numbers.end {
            let next = number.checked_add(1).ok_or_else(|| self.damaged())?;
            if let Some(block) = self.io.cache.get(self.key(number)?) {
                blocks.push(block);
                number = next;
                continue;
            }
            let most = number.saturating_add(self.section.grain.run()).min(fetching);
            let held = |at: &u64| self.key(*at).is_ok_and(|key| self.io.cache.holds(key));
            let end = (next..most).find(held).unwrap_or(most);
            let fetched = self.admitted(number..end)?;
            for (at, block) in (number..).zip(fetched.chunks(far(self.section.grain.block())).map(Arc::from)) {
                self.io.cache.put(self.key(at)?, &block);
                blocks.extend((at < numbers.end).then_some(block));
            }
            number = end;
        }
        Ok(blocks)
    }

    fn fetching(&self, end: u64) -> u64 {
        let grain = self.section.grain;
        if self.io.cache.reads_ahead() { grain.ahead(end).min(grain.holding(self.section.length)) } else { end }
    }

    fn admitted(&self, numbers: Range<u64>) -> Result<Vec<u8>, Failure> {
        let held = self.stretch(&numbers)?;
        let mut blocks = held.chunks(far(self.section.grain.block())).zip(numbers);
        blocks.try_for_each(|(block, number)| self.admit(number, block))?;
        Ok(held)
    }

    fn stretch(&self, numbers: &Range<u64>) -> Result<Vec<u8>, Failure> {
        let (block, section) = (self.section.grain.block(), self.section);
        let from = numbers.start.checked_mul(block).ok_or_else(|| self.damaged())?;
        let until = numbers.end.checked_mul(block).and_then(|end| end.min(section.length).checked_sub(from));
        let length = until.ok_or_else(|| self.damaged())?;
        let offset = section.offset.checked_add(from).ok_or_else(|| self.damaged())?;
        self.io.lasting(self.path, offset, length)
    }

    fn admit(&self, number: u64, block: &[u8]) -> Result<(), Failure> {
        let sum = self.sums.get(far(number)).copied().map(u64::from_le_bytes);
        if sum == Some(checksum(block)) { Ok(()) } else { Err(self.damaged()) }
    }

    fn key(&self, number: u64) -> Result<BlockKey, Failure> {
        let within = number.checked_mul(self.section.grain.block());
        let block = within.and_then(|within| self.section.offset.checked_add(within)).ok_or_else(|| self.damaged())?;
        Ok(BlockKey { file: self.file, block })
    }
}

pub(crate) fn loan(reader: &SectionReader<'_>, range: Range<u64>) -> Result<Loan, Failure> {
    if let Some(blocks) = reader.section.block_around(&range) {
        let start = blocks.start.checked_mul(reader.section.grain.block()).ok_or_else(|| reader.damaged())?;
        let block = reader.cached(blocks)?.pop().ok_or_else(|| reader.damaged())?;
        return Ok(Loan { bytes: block, start, copied: 0 });
    }
    let start = range.start;
    let joined = reader.gathered(&[range])?;
    Ok(Loan { copied: wide(joined.len()), bytes: joined.into(), start })
}

pub(crate) fn in_runs(reader: &SectionReader<'_>, take: &mut dyn FnMut(&[u8])) -> Result<(), Failure> {
    let Held { grain, length, .. } = reader.section;
    let blocks = grain.holding(*length);
    let mut from = 0;
    while from < blocks {
        let to = from.saturating_add(grain.run()).min(blocks);
        take(&reader.admitted(from..to)?);
        from = to;
    }
    Ok(())
}

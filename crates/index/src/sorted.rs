use std::collections::VecDeque;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::{at, far, thin, wide};
use sift_core::wire::{Damaged, Writer};
use sift_store::container::{Container, Imprint, Packer};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::sieve::{Probe, Sieve, Sifting};

const GROUP: u32 = 1 << 10;
const PROBE: usize = 8;
const NUMBER: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Numbered<const N: usize> {
    pub key: [u8; N],
    pub number: u32,
}

#[derive(Clone, Copy)]
pub struct Tags {
    entries: &'static str,
    heads: &'static str,
    sieve: &'static str,
}

pub const HASHES: Tags = Tags { entries: "by-hash", heads: "hash-heads", sieve: "hash-sieve" };
pub const KEYS: Tags = Tags { entries: "by-key", heads: "key-heads", sieve: "key-sieve" };

fn probe(key: &[u8]) -> Probe {
    let (halves, _) = key.as_chunks::<PROBE>();
    let half = |place: usize| halves.get(place).copied().map_or(0, u64::from_le_bytes);
    Probe::halves(half(0), half(1))
}

pub struct Ordered {
    packer: Packer,
    tags: Tags,
    entered: u32,
    heads: Writer,
    sifting: Sifting,
    counts: Vec<u8>,
}

impl Ordered {
    pub(crate) fn begin(mut packer: Packer, tags: Tags, entries: u32, counts: Vec<u8>) -> Result<Self, Failure> {
        packer.section(tags.entries)?;
        let (heads, sifting) = (Writer::default(), Sifting::new(u64::from(entries)));
        Ok(Self { packer, tags, entered: 0, heads, sifting, counts })
    }

    pub fn entry<const N: usize>(&mut self, key: &[u8; N], number: u32) -> Result<(), Failure> {
        if self.entered.is_multiple_of(GROUP) {
            self.heads.raw(key);
        }
        self.entered = self.entered.saturating_add(1);
        self.sifting.add(&probe(key));
        self.packer.write(key)?;
        self.packer.write(&number.to_le_bytes())
    }

    pub fn finish(mut self) -> Result<Imprint, Failure> {
        let last =
            [(self.tags.heads, self.heads.finish()), (self.tags.sieve, self.sifting.finish()), ("counts", self.counts)];
        for (tag, bytes) in last {
            self.packer.section(tag)?;
            self.packer.write(&bytes)?;
        }
        self.packer.finish()
    }
}

pub struct Sorted<const N: usize> {
    container: Arc<Container>,
    tags: Tags,
    count: u32,
    heads: Vec<[u8; N]>,
    sieve: Mutex<Option<Arc<Sieve>>>,
}

impl<const N: usize> Sorted<N> {
    fn width() -> u64 {
        wide(N.saturating_add(NUMBER))
    }

    pub(crate) fn open(io: Io<'_>, container: Arc<Container>, tags: Tags, count: u32) -> Result<Self, Failure> {
        let firsts = container.whole(io, tags.heads)?;
        let (heads, rest) = firsts.as_chunks::<N>();
        let ordered = heads.windows(2).all(|pair| matches!(pair, [one, next] if one <= next));
        let whole = rest.is_empty()
            && heads.len() == at(count.div_ceil(GROUP))
            && container.length(tags.entries) == u64::from(count).saturating_mul(Self::width());
        if !whole || !ordered {
            return Err(container.damaged());
        }
        Ok(Self { heads: heads.to_vec(), container, tags, count, sieve: Mutex::default() })
    }

    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    pub fn find(&self, io: Io<'_>, key: &[u8; N]) -> Result<Option<u32>, Failure> {
        let Some(group) = self.heads.partition_point(|head| head <= key).checked_sub(1) else { return Ok(None) };
        if !self.sieve(io)?.maybe(&probe(key)) {
            return Ok(None);
        }
        let first = thin(group).saturating_mul(GROUP);
        let held = self.at(io, first..first.saturating_add(GROUP))?;
        let place = held.partition_point(|entry| entry.key < *key);
        Ok(held.get(place).filter(|entry| entry.key == *key).map(|entry| entry.number))
    }

    pub fn at(&self, io: Io<'_>, places: Range<u32>) -> Result<Vec<Numbered<N>>, Failure> {
        let places = u64::from(places.start.min(self.count))..u64::from(places.end.min(self.count));
        let width = Self::width();
        let bytes = self.container.read(
            io,
            self.tags.entries,
            places.start.saturating_mul(width)..places.end.saturating_mul(width),
        )?;
        let entries: Vec<Numbered<N>> = bytes.chunks_exact(N.saturating_add(NUMBER)).map(Self::entry).collect();
        let ordered = entries.windows(2).all(|pair| matches!(pair, [one, next] if one.key <= next.key));
        let sound = entries
            .iter()
            .enumerate()
            .all(|(offset, entry)| self.sound(thin(far(places.start).saturating_add(offset)), entry));
        if ordered && sound { Ok(entries) } else { Err(self.container.damaged()) }
    }

    fn sound(&self, place: u32, entry: &Numbered<N>) -> bool {
        if entry.number >= self.count {
            return false;
        }
        let group = at(place / GROUP);
        let above = self.heads.get(group).is_none_or(|head| entry.key >= *head);
        let below = self.heads.get(group.saturating_add(1)).is_none_or(|head| entry.key <= *head);
        let first = !place.is_multiple_of(GROUP) || self.heads.get(group).is_none_or(|head| entry.key == *head);
        above && below && first
    }

    fn entry(bytes: &[u8]) -> Numbered<N> {
        let key = std::array::from_fn(|place| bytes.get(place).copied().unwrap_or_default());
        let number = std::array::from_fn(|byte| bytes.get(N.saturating_add(byte)).copied().unwrap_or_default());
        Numbered { key, number: u32::from_le_bytes(number) }
    }

    fn sieve(&self, io: Io<'_>) -> Result<Arc<Sieve>, Failure> {
        let mut held = locked(&self.sieve);
        if let Some(sieve) = held.as_ref() {
            return Ok(Arc::clone(sieve));
        }
        let read =
            Sieve::read(&self.container.whole(io, self.tags.sieve)?).map_err(|Damaged| self.container.damaged())?;
        Ok(Arc::clone(held.insert(Arc::new(read))))
    }
}

struct TableCursor<'a, const N: usize> {
    table: &'a Sorted<N>,
    number: usize,
    next: u32,
    queue: VecDeque<Numbered<N>>,
}

impl<const N: usize> TableCursor<'_, N> {
    fn front(&mut self, io: Io<'_>, kept: &dyn Fn(usize, u32) -> Option<u32>) -> Result<Option<[u8; N]>, Failure> {
        while self.queue.is_empty() && self.next < self.table.count {
            let until = self.table.count.min(self.next.saturating_add(GROUP));
            let held = self.table.at(io, self.next..until)?;
            let renumbered = held
                .into_iter()
                .filter_map(|entry| Some(Numbered { number: kept(self.number, entry.number)?, ..entry }));
            self.queue.extend(renumbered);
            self.next = until;
        }
        Ok(self.queue.front().map(|entry| entry.key))
    }
}

pub(crate) fn merge<const N: usize>(
    io: Io<'_>,
    tables: &[&Sorted<N>],
    kept: &dyn Fn(usize, u32) -> Option<u32>,
    into: &mut Ordered,
) -> Result<(), Failure> {
    let opened = |(number, table)| TableCursor { table, number, next: 0, queue: VecDeque::new() };
    let mut cursors: Vec<TableCursor<'_, N>> = tables.iter().copied().enumerate().map(opened).collect();
    loop {
        let mut least: Option<([u8; N], usize)> = None;
        for current in &mut cursors {
            if let Some(key) = current.front(io, kept)?
                && least.is_none_or(|(held, _)| key < held)
            {
                least = Some((key, current.number));
            }
        }
        let Some((key, number)) = least else { return Ok(()) };
        let chosen = cursors.get_mut(number).and_then(|chosen| chosen.queue.pop_front());
        chosen.into_iter().try_for_each(|entry| into.entry(&key, entry.number))?;
    }
}

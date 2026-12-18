use std::collections::VecDeque;
use std::ops::Range;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::num::{at, thin, wide};
use sift_core::wire::Writer;
use sift_store::container::{Container, Packer};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::sieve::{Probe, Sieve, Sifting};

const GROUP: u32 = 1 << 10;

#[derive(Clone, Copy)]
pub struct Tags {
    entries: &'static str,
    heads: &'static str,
    sieve: &'static str,
}

pub const HASHES: Tags = Tags { entries: "by-hash", heads: "hash-heads", sieve: "hash-sieve" };
pub const KEYS: Tags = Tags { entries: "by-key", heads: "key-heads", sieve: "key-sieve" };

fn probe(key: &[u8]) -> Probe {
    let half =
        |from: usize| key.get(from..from + 8).and_then(|eight| eight.try_into().ok()).map_or(0, u64::from_le_bytes);
    Probe::halves(half(0), half(8))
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
        self.entered += 1;
        self.sifting.add(&probe(key));
        self.packer.write(key)?;
        self.packer.write(&number.to_le_bytes())
    }

    pub fn finish(mut self) -> Result<(), Failure> {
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
    pub(crate) fn open(io: Io<'_>, container: Arc<Container>, tags: Tags, count: u32) -> Result<Self, Failure> {
        let firsts = container.whole(io, tags.heads)?;
        let (heads, rest) = firsts.as_chunks::<N>();
        let whole = rest.is_empty()
            && heads.len() == at(count.div_ceil(GROUP))
            && container.length(tags.entries) == u64::from(count) * wide(N + 4);
        if !whole {
            return Err(container.damaged());
        }
        Ok(Self { heads: heads.to_vec(), container, tags, count, sieve: Mutex::default() })
    }

    pub fn find(&self, io: Io<'_>, key: &[u8; N]) -> Result<Option<u32>, Failure> {
        let Some(group) = self.heads.partition_point(|head| head <= key).checked_sub(1) else { return Ok(None) };
        if !self.sieve(io)?.maybe(&probe(key)) {
            return Ok(None);
        }
        let first = thin(group).saturating_mul(GROUP);
        let held = self.at(io, first..first.saturating_add(GROUP))?;
        let found = held.binary_search_by(|(one, _)| one.cmp(key)).ok().and_then(|found| held.get(found));
        Ok(found.map(|(_, number)| *number))
    }

    pub fn at(&self, io: Io<'_>, places: Range<u32>) -> Result<Vec<([u8; N], u32)>, Failure> {
        let places = u64::from(places.start.min(self.count))..u64::from(places.end.min(self.count));
        let width = wide(N + 4);
        let bytes = self.container.read(io, self.tags.entries, places.start * width..places.end * width)?;
        let split = |entry: &[u8]| {
            let (key, number) = entry.split_at_checked(N)?;
            Some((<[u8; N]>::try_from(key).ok()?, u32::from_le_bytes(number.try_into().ok()?)))
        };
        Ok(bytes.chunks_exact(N + 4).filter_map(split).collect())
    }

    fn sieve(&self, io: Io<'_>) -> Result<Arc<Sieve>, Failure> {
        let mut held = locked(&self.sieve);
        if let Some(sieve) = held.as_ref() {
            return Ok(Arc::clone(sieve));
        }
        let read = Sieve::read(&self.container.whole(io, self.tags.sieve)?).map_err(|_| self.container.damaged())?;
        Ok(Arc::clone(held.insert(Arc::new(read))))
    }
}

struct TableCursor<'a, const N: usize> {
    table: &'a Sorted<N>,
    number: usize,
    next: u32,
    queue: VecDeque<([u8; N], u32)>,
}

impl<const N: usize> TableCursor<'_, N> {
    fn front(&mut self, io: Io<'_>, kept: &dyn Fn(usize, u32) -> Option<u32>) -> Result<Option<[u8; N]>, Failure> {
        while self.queue.is_empty() && self.next < self.table.count {
            let until = self.table.count.min(self.next.saturating_add(GROUP));
            let held = self.table.at(io, self.next..until)?;
            self.queue.extend(held.into_iter().filter_map(|(key, held)| Some((key, kept(self.number, held)?))));
            self.next = until;
        }
        Ok(self.queue.front().map(|(key, _)| *key))
    }
}

pub(crate) fn merged<const N: usize>(
    io: Io<'_>,
    tables: &[&Sorted<N>],
    kept: &dyn Fn(usize, u32) -> Option<u32>,
    into: &mut Ordered,
) -> Result<(), Failure> {
    let cursor = |(number, table)| TableCursor { table, number, next: 0, queue: VecDeque::new() };
    let mut cursors: Vec<TableCursor<'_, N>> = tables.iter().copied().enumerate().map(cursor).collect();
    loop {
        let mut least: Option<([u8; N], usize)> = None;
        for cursor in &mut cursors {
            if let Some(key) = cursor.front(io, kept)?
                && least.is_none_or(|(held, _)| key < held)
            {
                least = Some((key, cursor.number));
            }
        }
        let Some((key, number)) = least else { return Ok(()) };
        if let Some((_, held)) = cursors.get_mut(number).and_then(|cursor| cursor.queue.pop_front()) {
            into.entry(&key, held)?;
        }
    }
}

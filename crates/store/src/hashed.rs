use std::ops::Range;

use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::container::Container;
use crate::failure::Failure;
use crate::files::Io;
use crate::manifest::{HASH_LENGTH, read_hash};

pub(crate) const HASHED: usize = 256;

#[derive(Clone, Copy)]
pub(crate) struct Holding {
    pub(crate) content: ContentHash,
    pub(crate) ordinal: u64,
}

pub(crate) struct Blocked {
    pub(crate) bytes: Vec<u8>,
    pub(crate) head: Vec<u8>,
}

pub(crate) struct HeadedRows {
    pub(crate) rows: &'static str,
    pub(crate) heads: &'static str,
}

pub(crate) struct Hashed {
    first: ContentHash,
    range: Range<u64>,
}

pub(crate) struct HashIndex {
    rows: &'static str,
    heads: Vec<Hashed>,
}

pub(crate) fn counted(records: u64, block: usize) -> Vec<u8> {
    let mut count = Writer::default();
    count.number(records.div_ceil(wide(block)));
    count.finish()
}

pub(crate) fn order(holdings: &mut [Holding]) {
    holdings.sort_unstable_by_key(|holding| (holding.content, holding.ordinal));
}

pub(crate) fn contents_block(group: &[Holding], start: u64) -> Blocked {
    let (mut contents, mut head) = (Writer::default(), Writer::default());
    for holding in group {
        contents.raw(holding.content.bytes());
        contents.number(holding.ordinal);
    }
    head.raw(group.first().map_or(&[0; HASH_LENGTH], |holding| holding.content.bytes()));
    head.number(start);
    head.number(contents.written());
    Blocked { bytes: contents.finish(), head: head.finish() }
}

impl HashIndex {
    pub(crate) fn open(io: Io<'_>, container: &Container, sections: &HeadedRows) -> Result<Self, Failure> {
        let heads = container.whole(io, sections.heads)?;
        let heads = hash_blocks(&heads, container.length(sections.rows)).map_err(|Damaged| container.damaged())?;
        Ok(Self { rows: sections.rows, heads })
    }

    pub(crate) fn ordinals(
        &self,
        io: Io<'_>,
        container: &Container,
        content: &ContentHash,
    ) -> Result<Vec<u64>, Failure> {
        let mut ordinals = Vec::new();
        for head in self.holding(content) {
            ordinals.extend(self.matching(io, container, head, content)?);
        }
        ordinals.sort_unstable();
        Ok(ordinals)
    }

    pub(crate) fn holding(&self, content: &ContentHash) -> impl Iterator<Item = &Hashed> {
        let first = self.heads.partition_point(|head| head.first < *content).saturating_sub(1);
        self.heads.iter().skip(first).take_while(|head| head.first <= *content)
    }

    pub(crate) fn matching(
        &self,
        io: Io<'_>,
        container: &Container,
        head: &Hashed,
        content: &ContentHash,
    ) -> Result<Vec<u64>, Failure> {
        let bytes = container.read(io, self.rows, head.range.clone())?;
        matching(&bytes, content).map_err(|Damaged| container.damaged())
    }
}

fn matching(bytes: &[u8], content: &ContentHash) -> Result<Vec<u64>, Damaged> {
    let mut reader = Reader::new(bytes);
    let mut matched = Vec::new();
    while !reader.is_empty() {
        let (hash, ordinal) = (reader.raw(HASH_LENGTH)?, reader.number()?);
        if hash == content.bytes() {
            matched.push(ordinal);
        }
    }
    Ok(matched)
}

fn hash_blocks(heads: &[u8], contents_end: u64) -> Result<Vec<Hashed>, Damaged> {
    let mut reader = Reader::new(heads);
    let mut hashed: Vec<Hashed> = Vec::new();
    for _ in 0..reader.number()? {
        let first = read_hash(&mut reader)?;
        if hashed.last().is_some_and(|before| before.first > first) {
            return Err(Damaged);
        }
        let (start, length) = (reader.number()?, reader.number()?);
        let end = start.checked_add(length).filter(|end| *end <= contents_end).ok_or(Damaged)?;
        hashed.push(Hashed { first, range: start..end });
    }
    Ok(hashed)
}

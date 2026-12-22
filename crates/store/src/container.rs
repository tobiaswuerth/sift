use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::hash::checksum;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::cache::BlockKey;
use crate::failure::Failure;
use crate::files::{Draft, Io};

pub const BLOCK: u64 = 64 << 10;
pub const FINE: u64 = 4 << 10;
const MAGIC: &[u8; 8] = b"SIFT4\0\0\x03";
const TAIL: u64 = 24;
const RUN: u64 = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grain {
    Coarse,
    Fine,
}

impl Grain {
    #[must_use]
    pub const fn block(self) -> u64 {
        match self {
            Self::Coarse => BLOCK,
            Self::Fine => FINE,
        }
    }

    const fn of(block: u64) -> Option<Self> {
        match block {
            BLOCK => Some(Self::Coarse),
            FINE => Some(Self::Fine),
            _ => None,
        }
    }

    const fn before(self, offset: u64) -> u64 {
        match self {
            Self::Coarse => offset / BLOCK,
            Self::Fine => offset / FINE,
        }
    }

    const fn holding(self, length: u64) -> u64 {
        match self {
            Self::Coarse => length.div_ceil(BLOCK),
            Self::Fine => length.div_ceil(FINE),
        }
    }

    const fn run(self) -> u64 {
        self.before(RUN)
    }
}

struct Section {
    tag: String,
    length: u64,
    grain: Grain,
    sums: Vec<u64>,
}

impl Section {
    fn empty(tag: &str, grain: Grain) -> Self {
        Self { tag: tag.to_owned(), length: 0, grain, sums: Vec::new() }
    }
}

struct Tail {
    size: u64,
    identity: u64,
}

struct Held {
    tag: String,
    offset: u64,
    length: u64,
    grain: Grain,
    sums: Range<usize>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Imprint {
    pub length: u64,
    pub identity: u64,
}

impl Imprint {
    pub fn admit(self, held: Self, path: &Path) -> Result<(), Failure> {
        if self == held { Ok(()) } else { Err(Failure::Damaged(path.to_owned())) }
    }
}

pub struct Packed {
    pub bytes: Vec<u8>,
    pub imprint: Imprint,
}

fn footed(sections: &[Section]) -> Packed {
    let mut footer = Writer::default();
    footer.number(wide(sections.len()));
    for section in sections {
        footer.text(&section.tag);
        footer.number(section.length);
        footer.number(section.grain.block());
        section.sums.iter().for_each(|sum| footer.long(*sum));
    }
    let mut end = footer.finish();
    let (size, identity) = (wide(end.len()), checksum(&end));
    end.extend_from_slice(&size.to_le_bytes());
    end.extend_from_slice(&identity.to_le_bytes());
    end.extend_from_slice(MAGIC);
    let held = sections.iter().fold(wide(MAGIC.len()), |held, section| held.saturating_add(section.length));
    Packed { imprint: Imprint { length: held.saturating_add(wide(end.len())), identity }, bytes: end }
}

pub struct Tagged<'a> {
    pub tag: &'a str,
    pub bytes: &'a [u8],
}

#[must_use]
pub fn packed(sections: &[Tagged<'_>]) -> Packed {
    let mut file = MAGIC.to_vec();
    let mut listed = Vec::new();
    for section in sections {
        let sums = section.bytes.chunks(far(BLOCK)).map(checksum).collect();
        listed.push(Section { length: wide(section.bytes.len()), sums, ..Section::empty(section.tag, Grain::Coarse) });
        file.extend_from_slice(section.bytes);
    }
    let end = footed(&listed);
    file.extend_from_slice(&end.bytes);
    Packed { bytes: file, imprint: end.imprint }
}

pub struct Packer {
    draft: Box<dyn Draft>,
    sections: Vec<Section>,
    block: Vec<u8>,
}

impl Packer {
    pub fn begin(draft: Box<dyn Draft>, tag: &str) -> Result<Self, Failure> {
        Self::begin_in(draft, tag, Grain::Coarse)
    }

    pub fn begin_in(mut draft: Box<dyn Draft>, tag: &str, grain: Grain) -> Result<Self, Failure> {
        draft.append(MAGIC)?;
        Ok(Self { draft, sections: vec![Section::empty(tag, grain)], block: Vec::with_capacity(far(BLOCK)) })
    }

    pub fn section(&mut self, tag: &str) -> Result<(), Failure> {
        self.section_in(tag, Grain::Coarse)
    }

    pub fn section_in(&mut self, tag: &str, grain: Grain) -> Result<(), Failure> {
        self.flush()?;
        self.sections.push(Section::empty(tag, grain));
        Ok(())
    }

    pub fn write(&mut self, mut bytes: &[u8]) -> Result<(), Failure> {
        let full = far(self.sections.last().map_or(BLOCK, |section| section.grain.block()));
        while !bytes.is_empty() {
            let room = full.saturating_sub(self.block.len());
            let (now, rest) = bytes.split_at(room.min(bytes.len()));
            self.block.extend_from_slice(now);
            bytes = rest;
            if self.block.len() == full {
                self.flush()?;
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn written(&self) -> u64 {
        self.sections.last().map_or(0, |section| section.length).saturating_add(wide(self.block.len()))
    }

    fn flush(&mut self) -> Result<(), Failure> {
        if let Some(section) = self.sections.last_mut().filter(|_| !self.block.is_empty()) {
            section.sums.push(checksum(&self.block));
            section.length = section.length.saturating_add(wide(self.block.len()));
            self.draft.append(&self.block)?;
        }
        self.block.clear();
        Ok(())
    }

    pub fn finish(mut self) -> Result<Imprint, Failure> {
        self.flush()?;
        let end = footed(&self.sections);
        self.draft.append(&end.bytes)?;
        self.draft.seal()?;
        Ok(end.imprint)
    }
}

pub struct Container {
    path: PathBuf,
    imprint: Imprint,
    sections: Vec<Held>,
    footer: Vec<u8>,
}

impl Container {
    pub fn open(io: Io<'_>, path: &Path) -> Result<Self, Failure> {
        let damaged = || Failure::Damaged(path.to_owned());
        let length = io.files.length(path)?;
        let body = length.checked_sub(TAIL).ok_or_else(damaged)?;
        let magic = io.exact(path, 0, wide(MAGIC.len()))?;
        let tail = tailed(&io.exact(path, body, TAIL)?).map_err(|Damaged| damaged())?;
        let start = body.checked_sub(tail.size).ok_or_else(damaged)?;
        let footer = io.exact(path, start, tail.size)?;
        let parsed = sections(&footer).map_err(|Damaged| damaged())?;
        let sound = magic.as_slice() == MAGIC.as_slice() && checksum(&footer) == tail.identity && parsed.end == start;
        if sound {
            let held = Self {
                path: path.to_owned(),
                imprint: Imprint { length, identity: tail.identity },
                sections: parsed.sections,
                footer,
            };
            Ok(held)
        } else {
            Err(damaged())
        }
    }

    #[must_use]
    pub const fn imprint(&self) -> Imprint {
        self.imprint
    }

    pub fn sound(io: Io<'_>, path: &Path, named: Imprint) -> Result<(), Failure> {
        let container = Self::open(io, path)?;
        named.admit(container.imprint, path)?;
        container.check(io)
    }

    fn check(&self, io: Io<'_>) -> Result<(), Failure> {
        for section in &self.sections {
            let blocks = section.grain.holding(section.length);
            let mut from = 0;
            while from < blocks {
                let to = from.saturating_add(section.grain.run()).min(blocks);
                self.fetched(io, section, from..to)?;
                from = to;
            }
        }
        Ok(())
    }

    #[must_use]
    pub fn damaged(&self) -> Failure {
        Failure::Damaged(self.path.clone())
    }

    #[must_use]
    pub fn length(&self, tag: &str) -> u64 {
        self.sections.iter().find(|section| section.tag == tag).map_or(0, |section| section.length)
    }

    pub fn whole(&self, io: Io<'_>, tag: &str) -> Result<Vec<u8>, Failure> {
        self.read(io, tag, 0..self.length(tag))
    }

    pub fn read(&self, io: Io<'_>, tag: &str, range: Range<u64>) -> Result<Vec<u8>, Failure> {
        let found = self.sections.iter().find(|section| section.tag == tag);
        let section = found.ok_or_else(|| self.damaged())?;
        let length =
            range.end.checked_sub(range.start).filter(|_| range.end <= section.length).ok_or_else(|| self.damaged())?;
        let (grain, first) = (section.grain, section.grain.before(range.start));
        let blocks = self.blocks(io, section, first..grain.holding(range.end))?;
        let mut bytes = Vec::with_capacity(far(length));
        for (number, block) in (first..).zip(&blocks) {
            let base = number.checked_mul(grain.block()).ok_or_else(|| self.damaged())?;
            let from = far(range.start.saturating_sub(base));
            let to = far(range.end.saturating_sub(base).min(grain.block()));
            bytes.extend_from_slice(block.get(from..to).ok_or_else(|| self.damaged())?);
        }
        Ok(bytes)
    }

    fn blocks(&self, io: Io<'_>, section: &Held, numbers: Range<u64>) -> Result<Vec<Arc<[u8]>>, Failure> {
        let span = numbers.end.checked_sub(numbers.start).ok_or_else(|| self.damaged())?;
        let mut blocks = Vec::with_capacity(far(span));
        let mut number = numbers.start;
        while number < numbers.end {
            let cached = block_key(self.imprint.identity, section, number).ok_or_else(|| self.damaged())?;
            if let Some(block) = io.cache.get(cached) {
                blocks.push(block);
                number = number.checked_add(1).ok_or_else(|| self.damaged())?;
                continue;
            }
            let end =
                tail_end(io, self.imprint.identity, section, number, numbers.end).ok_or_else(|| self.damaged())?;
            for (at, block) in (number..).zip(self.fetched(io, section, number..end)?) {
                let key = block_key(self.imprint.identity, section, at).ok_or_else(|| self.damaged())?;
                io.cache.put(key, &block);
                blocks.push(block);
            }
            number = end;
        }
        Ok(blocks)
    }

    fn fetched(&self, io: Io<'_>, section: &Held, numbers: Range<u64>) -> Result<Vec<Arc<[u8]>>, Failure> {
        let block = section.grain.block();
        let from = numbers.start.checked_mul(block).ok_or_else(|| self.damaged())?;
        let until = numbers.end.checked_mul(block).and_then(|end| end.min(section.length).checked_sub(from));
        let length = until.ok_or_else(|| self.damaged())?;
        let offset = section.offset.checked_add(from).ok_or_else(|| self.damaged())?;
        let bytes = io.exact(&self.path, offset, length)?;
        let start_block = usize::try_from(numbers.start).map_err(|_refused| self.damaged())?;
        let span = start_block.checked_mul(8).ok_or_else(|| self.damaged())?;
        let at = section.sums.start.checked_add(span).ok_or_else(|| self.damaged())?;
        let sums = self.footer.get(at..section.sums.end).ok_or_else(|| self.damaged())?.as_chunks::<8>().0;
        bytes
            .chunks(far(block))
            .zip(sums)
            .map(
                |(block, sum)| {
                    if checksum(block) == u64::from_le_bytes(*sum) { Ok(Arc::from(block)) } else { Err(self.damaged()) }
                },
            )
            .collect()
    }
}

fn tail_end(io: Io<'_>, file: u64, section: &Held, number: u64, limit: u64) -> Option<u64> {
    let most = number.checked_add(section.grain.run())?.min(limit);
    let held = |at: &u64| block_key(file, section, *at).is_some_and(|key| io.cache.holds(key));
    Some((number.checked_add(1)?..most).find(held).unwrap_or(most))
}

fn block_key(file: u64, section: &Held, number: u64) -> Option<BlockKey> {
    let block = number.checked_mul(section.grain.block()).and_then(|within| section.offset.checked_add(within))?;
    Some(BlockKey { file, block })
}

fn tailed(tail: &[u8]) -> Result<Tail, Damaged> {
    let mut reader = Reader::new(tail);
    let (size, identity) = (reader.long()?, reader.long()?);
    if reader.raw(MAGIC.len())? == MAGIC { Ok(Tail { size, identity }) } else { Err(Damaged) }
}

struct ContainerFooter {
    sections: Vec<Held>,
    end: u64,
}

fn sections(footer: &[u8]) -> Result<ContainerFooter, Damaged> {
    let mut reader = Reader::new(footer);
    let mut sections = Vec::new();
    let mut offset = wide(MAGIC.len());
    for _ in 0..reader.number()? {
        let tag = reader.text()?.to_owned();
        let length = reader.number()?;
        let grain = Grain::of(reader.number()?).ok_or(Damaged)?;
        let start = footer.len().saturating_sub(reader.rest().len());
        let count = grain.holding(length).checked_mul(8).ok_or(Damaged)?;
        reader.raw(far(count))?;
        let end = footer.len().saturating_sub(reader.rest().len());
        sections.push(Held { tag, offset, length, grain, sums: start..end });
        offset = offset.checked_add(length).ok_or(Damaged)?;
    }
    if reader.is_empty() { Ok(ContainerFooter { sections, end: offset }) } else { Err(Damaged) }
}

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
const MAGIC: &[u8; 8] = b"SIFT4\0\0\x02";
const TAIL: u64 = 24;
const RUN: u64 = 8 << 20;

struct Section {
    tag: String,
    offset: u64,
    length: u64,
    sums: Vec<u64>,
}

impl Section {
    fn empty(tag: &str) -> Self {
        Self { tag: tag.to_owned(), offset: 0, length: 0, sums: Vec::new() }
    }

    const fn end(&self) -> u64 {
        self.offset.saturating_add(self.length)
    }
}

struct Tail {
    size: u64,
    identity: u64,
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
        listed.push(Section { length: wide(section.bytes.len()), sums, ..Section::empty(section.tag) });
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
    pub fn begin(mut draft: Box<dyn Draft>, tag: &str) -> Result<Self, Failure> {
        draft.append(MAGIC)?;
        Ok(Self { draft, sections: vec![Section::empty(tag)], block: Vec::with_capacity(far(BLOCK)) })
    }

    pub fn section(&mut self, tag: &str) -> Result<(), Failure> {
        self.flush()?;
        self.sections.push(Section::empty(tag));
        Ok(())
    }

    pub fn write(&mut self, mut bytes: &[u8]) -> Result<(), Failure> {
        while !bytes.is_empty() {
            let room = far(BLOCK).saturating_sub(self.block.len());
            let (now, rest) = bytes.split_at(room.min(bytes.len()));
            self.block.extend_from_slice(now);
            bytes = rest;
            if self.block.len() == far(BLOCK) {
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
    sections: Vec<Section>,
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
        let sections = sections(&footer).map_err(|Damaged| damaged())?;
        let end = sections.last().map_or_else(|| wide(MAGIC.len()), Section::end);
        if magic.as_slice() == MAGIC.as_slice() && checksum(&footer) == tail.identity && end == start {
            Ok(Self { path: path.to_owned(), imprint: Imprint { length, identity: tail.identity }, sections })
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
            let blocks = section.length.div_ceil(BLOCK);
            let mut from = 0;
            while from < blocks {
                let to = from.saturating_add(RUN / BLOCK).min(blocks);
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
        let section = found.filter(|section| (range.start..=section.length).contains(&range.end));
        let section = section.ok_or_else(|| self.damaged())?;
        let first = range.start / BLOCK;
        let blocks = self.blocks(io, section, first..range.end.div_ceil(BLOCK))?;
        let mut bytes = Vec::with_capacity(far(range.end.saturating_sub(range.start)));
        for (number, block) in (first..).zip(&blocks) {
            let base = number.saturating_mul(BLOCK);
            let from = far(range.start.saturating_sub(base));
            let to = far(range.end.saturating_sub(base).min(BLOCK));
            bytes.extend_from_slice(block.get(from..to).ok_or_else(|| self.damaged())?);
        }
        Ok(bytes)
    }

    fn blocks(&self, io: Io<'_>, section: &Section, numbers: Range<u64>) -> Result<Vec<Arc<[u8]>>, Failure> {
        let key = |number: u64| BlockKey {
            file: self.imprint.identity,
            block: section.offset.saturating_add(number.saturating_mul(BLOCK)),
        };
        let mut blocks = Vec::with_capacity(far(numbers.end.saturating_sub(numbers.start)));
        let mut number = numbers.start;
        while number < numbers.end {
            if let Some(block) = io.cache.get(key(number)) {
                blocks.push(block);
                number = number.saturating_add(1);
                continue;
            }
            let most = number.saturating_add(RUN / BLOCK).min(numbers.end);
            let end = (number.saturating_add(1)..most).find(|next| io.cache.holds(key(*next))).unwrap_or(most);
            for (at, block) in (number..).zip(self.fetched(io, section, number..end)?) {
                io.cache.put(key(at), &block);
                blocks.push(block);
            }
            number = end;
        }
        Ok(blocks)
    }

    fn fetched(&self, io: Io<'_>, section: &Section, numbers: Range<u64>) -> Result<Vec<Arc<[u8]>>, Failure> {
        let from = numbers.start.saturating_mul(BLOCK);
        let length = numbers.end.saturating_mul(BLOCK).min(section.length).saturating_sub(from);
        let bytes = io.exact(&self.path, section.offset.saturating_add(from), length)?;
        let sums = section.sums.iter().skip(far(numbers.start));
        bytes
            .chunks(far(BLOCK))
            .zip(sums)
            .map(|(block, sum)| if checksum(block) == *sum { Ok(Arc::from(block)) } else { Err(self.damaged()) })
            .collect()
    }
}

fn tailed(tail: &[u8]) -> Result<Tail, Damaged> {
    let mut reader = Reader::new(tail);
    let (size, identity) = (reader.long()?, reader.long()?);
    if reader.raw(MAGIC.len())? == MAGIC { Ok(Tail { size, identity }) } else { Err(Damaged) }
}

fn sections(footer: &[u8]) -> Result<Vec<Section>, Damaged> {
    let mut reader = Reader::new(footer);
    let mut sections = Vec::new();
    let mut offset = wide(MAGIC.len());
    for _ in 0..reader.number()? {
        let tag = reader.text()?.to_owned();
        let length = reader.number()?;
        let mut sums = Vec::new();
        for _ in 0..length.div_ceil(BLOCK) {
            sums.push(reader.long()?);
        }
        sections.push(Section { tag, offset, length, sums });
        offset = offset.checked_add(length).ok_or(Damaged)?;
    }
    if reader.is_empty() { Ok(sections) } else { Err(Damaged) }
}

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

fn footed(sections: &[Section]) -> Vec<u8> {
    let mut footer = Writer::default();
    footer.number(wide(sections.len()));
    for section in sections {
        footer.text(&section.tag);
        footer.number(section.length);
        section.sums.iter().for_each(|sum| footer.fixed(*sum));
    }
    let mut end = footer.finish();
    let (length, sum) = (wide(end.len()), checksum(&end));
    end.extend_from_slice(&length.to_le_bytes());
    end.extend_from_slice(&sum.to_le_bytes());
    end.extend_from_slice(MAGIC);
    end
}

#[must_use]
pub fn packed(sections: &[(&str, &[u8])]) -> Vec<u8> {
    let mut file = MAGIC.to_vec();
    let mut listed = Vec::new();
    for (tag, bytes) in sections {
        let sums = bytes.chunks(far(BLOCK)).map(checksum).collect();
        listed.push(Section { tag: (*tag).to_owned(), offset: 0, length: wide(bytes.len()), sums });
        file.extend_from_slice(bytes);
    }
    file.extend_from_slice(&footed(&listed));
    file
}

pub struct Packer {
    draft: Box<dyn Draft>,
    sections: Vec<Section>,
    block: Vec<u8>,
}

impl Packer {
    pub fn begin(mut draft: Box<dyn Draft>, tag: &str) -> Result<Self, Failure> {
        draft.append(MAGIC)?;
        let first = Section { tag: tag.to_owned(), offset: 0, length: 0, sums: Vec::new() };
        Ok(Self { draft, sections: vec![first], block: Vec::with_capacity(far(BLOCK)) })
    }

    pub fn section(&mut self, tag: &str) -> Result<(), Failure> {
        self.flush()?;
        self.sections.push(Section { tag: tag.to_owned(), offset: 0, length: 0, sums: Vec::new() });
        Ok(())
    }

    pub fn write(&mut self, mut bytes: &[u8]) -> Result<(), Failure> {
        while !bytes.is_empty() {
            let room = far(BLOCK) - self.block.len();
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
        self.sections.last().map_or(0, |section| section.length) + wide(self.block.len())
    }

    fn flush(&mut self) -> Result<(), Failure> {
        if let Some(section) = self.sections.last_mut().filter(|_| !self.block.is_empty()) {
            section.sums.push(checksum(&self.block));
            section.length += wide(self.block.len());
            self.draft.append(&self.block)?;
        }
        self.block.clear();
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), Failure> {
        self.flush()?;
        self.draft.append(&footed(&self.sections))?;
        self.draft.seal()
    }
}

pub struct Container {
    path: PathBuf,
    identity: u64,
    sections: Vec<Section>,
}

impl Container {
    pub fn open(io: Io<'_>, path: &Path) -> Result<Self, Failure> {
        let damaged = || Failure::Damaged(path.to_owned());
        let body = io.files.length(path)?.checked_sub(TAIL).ok_or_else(damaged)?;
        let tail = io.files.read(path, body, TAIL, io.deadline)?;
        let (size, identity) = tailed(&tail).map_err(|_| damaged())?;
        let start = body.checked_sub(size).ok_or_else(damaged)?;
        let footer = io.files.read(path, start, size, io.deadline)?;
        let sections = sections(&footer).map_err(|_| damaged())?;
        let end = sections.last().map_or(wide(MAGIC.len()), |last| last.offset + last.length);
        if checksum(&footer) == identity && end == start {
            Ok(Self { path: path.to_owned(), identity, sections })
        } else {
            Err(damaged())
        }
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
        let found = self.sections.iter().enumerate().find(|(_, section)| section.tag == tag);
        let within = found.filter(|(_, section)| range.start <= range.end && range.end <= section.length);
        let (place, section) = within.ok_or_else(|| self.damaged())?;
        let first = range.start / BLOCK;
        let blocks = self.blocks(io, (wide(place), section), first..range.end.div_ceil(BLOCK))?;
        let mut bytes = Vec::with_capacity(far(range.end - range.start));
        for (number, block) in (first..).zip(&blocks) {
            let base = number * BLOCK;
            let from = far(range.start.saturating_sub(base));
            let to = far((range.end - base).min(BLOCK));
            bytes.extend_from_slice(block.get(from..to).unwrap_or_default());
        }
        Ok(bytes)
    }

    fn blocks(&self, io: Io<'_>, section: (u64, &Section), numbers: Range<u64>) -> Result<Vec<Arc<[u8]>>, Failure> {
        let key = |number: u64| BlockKey { file: self.identity, block: (section.0 << 40) | number };
        let mut blocks = Vec::with_capacity(far(numbers.end.saturating_sub(numbers.start)));
        let mut number = numbers.start;
        while number < numbers.end {
            if let Some(block) = io.cache.get(key(number)) {
                blocks.push(block);
                number += 1;
                continue;
            }
            let most = (number + RUN / BLOCK).min(numbers.end);
            let end = (number + 1..most).find(|next| io.cache.holds(key(*next))).unwrap_or(most);
            for (number, block) in (number..).zip(self.fetched(io, section.1, number..end)?) {
                io.cache.put(key(number), &block);
                blocks.push(block);
            }
            number = end;
        }
        Ok(blocks)
    }

    fn fetched(&self, io: Io<'_>, section: &Section, numbers: Range<u64>) -> Result<Vec<Arc<[u8]>>, Failure> {
        let from = numbers.start * BLOCK;
        let length = (numbers.end * BLOCK).min(section.length).saturating_sub(from);
        let bytes = io.files.read(&self.path, section.offset + from, length, io.deadline)?;
        let sums = section.sums.get(far(numbers.start)..far(numbers.end)).unwrap_or_default();
        let checked = bytes
            .chunks(far(BLOCK))
            .zip(sums)
            .map(|(block, sum)| if checksum(block) == *sum { Ok(Arc::from(block)) } else { Err(self.damaged()) });
        let blocks: Vec<Arc<[u8]>> = checked.collect::<Result<_, _>>()?;
        if wide(blocks.len()) == numbers.end - numbers.start { Ok(blocks) } else { Err(self.damaged()) }
    }
}

fn tailed(tail: &[u8]) -> Result<(u64, u64), Damaged> {
    let mut reader = Reader::new(tail);
    let (size, sum) = (reader.fixed()?, reader.fixed()?);
    if reader.raw(MAGIC.len())? == MAGIC { Ok((size, sum)) } else { Err(Damaged) }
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
            sums.push(reader.fixed()?);
        }
        sections.push(Section { tag, offset, length, sums });
        offset = offset.checked_add(length).ok_or(Damaged)?;
    }
    if reader.is_empty() { Ok(sections) } else { Err(Damaged) }
}

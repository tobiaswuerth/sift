use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sift_core::hash::checksum;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::failure::Failure;
use crate::files::Io;

pub const BLOCK: u64 = 1 << 20;
const MARK: &[u8; 8] = b"SIFT4\0\0\x01";
const TAIL: u64 = 24;

#[must_use]
pub fn packed(sections: &[(&str, &[u8])]) -> Vec<u8> {
    let mut file = MARK.to_vec();
    let mut footer = Writer::default();
    footer.number(wide(sections.len()));
    for (tag, bytes) in sections {
        footer.text(tag);
        footer.number(wide(bytes.len()));
        for block in bytes.chunks(far(BLOCK)) {
            footer.fixed(checksum(block));
        }
        file.extend_from_slice(bytes);
    }
    let footer = footer.finish();
    file.extend_from_slice(&footer);
    file.extend_from_slice(&wide(footer.len()).to_le_bytes());
    file.extend_from_slice(&checksum(&footer).to_le_bytes());
    file.extend_from_slice(MARK);
    file
}

struct Section {
    tag: String,
    offset: u64,
    length: u64,
    sums: Vec<u64>,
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
        let end = sections.last().map_or(wide(MARK.len()), |last| last.offset + last.length);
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
        let (place, section) = within.ok_or_else(|| Failure::Damaged(self.path.clone()))?;
        let mut bytes = Vec::with_capacity(far(range.end - range.start));
        for number in range.start / BLOCK..range.end.div_ceil(BLOCK) {
            let block = self.block(io, (wide(place), section), number)?;
            let base = number * BLOCK;
            let from = far(range.start.saturating_sub(base));
            let to = far((range.end - base).min(BLOCK));
            bytes.extend_from_slice(block.get(from..to).unwrap_or_default());
        }
        Ok(bytes)
    }

    fn block(&self, io: Io<'_>, (place, section): (u64, &Section), number: u64) -> Result<Arc<[u8]>, Failure> {
        let key = (self.identity, (place << 40) | number);
        if let Some(block) = io.cache.get(key) {
            return Ok(block);
        }
        let size = (section.length - number * BLOCK).min(BLOCK);
        let bytes = io.files.read(&self.path, section.offset + number * BLOCK, size, io.deadline)?;
        if section.sums.get(far(number)).copied() != Some(checksum(&bytes)) {
            return Err(Failure::Damaged(self.path.clone()));
        }
        let block: Arc<[u8]> = bytes.into();
        io.cache.put(key, &block);
        Ok(block)
    }
}

fn tailed(tail: &[u8]) -> Result<(u64, u64), Damaged> {
    let mut reader = Reader::new(tail);
    let (size, sum) = (reader.fixed()?, reader.fixed()?);
    if reader.raw(MARK.len())? == MARK { Ok((size, sum)) } else { Err(Damaged) }
}

fn sections(footer: &[u8]) -> Result<Vec<Section>, Damaged> {
    let mut reader = Reader::new(footer);
    let mut sections = Vec::new();
    let mut offset = wide(MARK.len());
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

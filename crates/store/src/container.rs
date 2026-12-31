use std::ops::Range;
use std::path::{Path, PathBuf};

use sift_core::hash::checksum;
use sift_core::num::{far, wide};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::failure::Failure;
use crate::files::{Draft, Io};
pub use crate::section::{BLOCK, FINE, Grain, Loan};
use crate::section::{Held, SectionReader, in_runs, loan};

const MAGIC: &[u8; 8] = b"SIFT4\0\0\x04";
const TAIL: u64 = 24;
const SUM: u64 = 8;
const MOST_LISTED: u64 = 16 << 10;
pub const MOST_FILE_SECTIONS: u64 = 64;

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
        footer.byte(section.grain.tag());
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
        let full = far(BLOCK);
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
            section.sums.extend(self.block.chunks(far(section.grain.block())).map(checksum));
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
        let magic = io.lasting(path, 0, wide(MAGIC.len()))?;
        let tail = tailed(&io.lasting(path, body, TAIL)?).map_err(|Damaged| damaged())?;
        let start = body.checked_sub(tail.size).filter(|_| tail.size <= most_footer(body)).ok_or_else(damaged)?;
        let footer = io.lasting(path, start, tail.size)?;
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
        container.sections.iter().try_for_each(|section| in_runs(&container.reading(io, section)?, &mut |_run| ()))
    }

    fn reading<'a>(&'a self, io: Io<'a>, section: &'a Held) -> Result<SectionReader<'a>, Failure> {
        let sums = self.footer.get(section.sums.clone()).ok_or_else(|| self.damaged())?.as_chunks::<8>().0;
        Ok(SectionReader { io, path: &self.path, file: self.imprint.identity, section, sums })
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
        let section = tagged(self, tag)?;
        let mut bytes = Vec::with_capacity(far(section.length));
        in_runs(&self.reading(io, section)?, &mut |run| bytes.extend_from_slice(run))?;
        Ok(bytes)
    }

    pub fn read(&self, io: Io<'_>, tag: &str, range: Range<u64>) -> Result<Vec<u8>, Failure> {
        self.gathered(io, tag, &[range])
    }

    pub fn lend(&self, io: Io<'_>, tag: &str, range: Range<u64>) -> Result<Loan, Failure> {
        loan(&self.reading(io, tagged(self, tag)?)?, range)
    }

    pub fn gathered(&self, io: Io<'_>, tag: &str, ranges: &[Range<u64>]) -> Result<Vec<u8>, Failure> {
        self.reading(io, tagged(self, tag)?)?.gathered(ranges)
    }
}

fn tagged<'a>(container: &'a Container, tag: &str) -> Result<&'a Held, Failure> {
    container.sections.iter().find(|section| section.tag == tag).ok_or_else(|| container.damaged())
}

const fn most_footer(body: u64) -> u64 {
    (body / FINE).saturating_add(MOST_FILE_SECTIONS).saturating_mul(SUM).saturating_add(MOST_LISTED)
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
    let count = reader.number()?;
    if count > MOST_FILE_SECTIONS {
        return Err(Damaged);
    }
    let mut parsed = ContainerFooter { sections: Vec::new(), end: wide(MAGIC.len()) };
    for _ in 0..count {
        let tag = reader.text()?.to_owned();
        let length = reader.number()?;
        let grain = Grain::of(reader.byte()?)?;
        let start = footer.len().saturating_sub(reader.rest().len());
        let sums = grain.holding(length).checked_mul(8).ok_or(Damaged)?;
        reader.raw(far(sums))?;
        let end = footer.len().saturating_sub(reader.rest().len());
        parsed.sections.push(Held { tag, offset: parsed.end, length, grain, sums: start..end });
        parsed.end = parsed.end.checked_add(length).ok_or(Damaged)?;
    }
    if reader.is_empty() { Ok(parsed) } else { Err(Damaged) }
}

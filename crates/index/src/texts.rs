use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use sift_core::hash::ContentHash;
use sift_core::num::{at, far, thin, wide};
use sift_core::text::{Block, Converted, Kind, paths};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_store::container::{Container, packed};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::frames::{restored, squeezed};
use crate::lexicon::Place;

const FRAME: usize = 32 << 10;

#[derive(Default)]
pub struct TextWriter {
    contents: Writer,
    index: Writer,
    frames: Vec<u8>,
    marks: Writer,
    counted: (u64, u64, u64),
}

impl TextWriter {
    pub fn add(&mut self, hash: &ContentHash, converted: &Converted) {
        let (frames_before, marks_before) = (self.counted.1, self.counted.2);
        let mut line = 1;
        while line <= converted.lines() {
            let mut last = line;
            while last < converted.lines() && converted.start(last + 1) - converted.start(line) < FRAME {
                last += 1;
            }
            self.frame(converted.span(line, last).as_bytes(), line, last);
            line = last + 1;
        }
        for block in converted.blocks() {
            self.marks.byte(block.kind.tag());
            self.marks.number(u64::from(block.first_line));
            self.marks.number(u64::from(block.last_line));
            let heading = matches!(block.kind, Kind::Heading(_));
            self.marks.text(if heading { converted.title(block) } else { "" });
            self.counted.2 += 1;
        }
        self.contents.raw(hash.bytes());
        for number in [u64::from(converted.lines()), frames_before, self.counted.1, marks_before, self.counted.2] {
            self.contents.number(number);
        }
        self.counted.0 += 1;
    }

    fn frame(&mut self, raw: &[u8], first: u32, last: u32) {
        let packed = squeezed(raw);
        let numbers = [wide(self.frames.len()), wide(packed.len()), wide(raw.len())];
        for number in numbers.into_iter().chain([u64::from(first), u64::from(last - first + 1)]) {
            self.index.number(number);
        }
        self.frames.extend_from_slice(&packed);
        self.counted.1 += 1;
    }

    #[must_use]
    pub fn finish(self) -> Vec<u8> {
        let mut counts = Writer::default();
        for count in [self.counted.0, self.counted.1, self.counted.2] {
            counts.number(count);
        }
        packed(&[
            ("counts", &counts.finish()),
            ("contents", &self.contents.finish()),
            ("frame-index", &self.index.finish()),
            ("frames", &self.frames),
            ("marks", &self.marks.finish()),
        ])
    }
}

struct Content {
    hash: ContentHash,
    lines: u32,
    frames: Range<usize>,
    marks: Range<usize>,
}

struct Frame {
    bytes: Range<u64>,
    raw: u64,
    first_line: u32,
    lines: u32,
}

pub struct Mark {
    pub block: Block,
    pub title: String,
}

pub struct Texts {
    container: Container,
    contents: Vec<Content>,
    frames: Vec<Frame>,
    marks: Vec<Mark>,
    places: HashMap<ContentHash, u32>,
}

impl Texts {
    pub fn open(io: Io<'_>, path: &Path) -> Result<Self, Failure> {
        let container = Container::open(io, path)?;
        let counts = container.whole(io, "counts")?;
        let sections = [container.whole(io, "contents")?, container.whole(io, "frame-index")?];
        let marks = container.whole(io, "marks")?;
        let parsed = parsed(&counts, &sections, &marks).map_err(|_| container.damaged())?;
        let hashes = parsed.0.iter().enumerate().map(|(number, content)| (content.hash, thin(number)));
        let places = hashes.collect();
        Ok(Self { container, contents: parsed.0, frames: parsed.1, marks: parsed.2, places })
    }

    #[must_use]
    pub fn count(&self) -> u32 {
        thin(self.contents.len())
    }

    #[must_use]
    pub fn find(&self, hash: &ContentHash) -> Option<u32> {
        self.places.get(hash).copied()
    }

    #[must_use]
    pub fn hash(&self, content: u32) -> Option<ContentHash> {
        self.contents.get(at(content)).map(|content| content.hash)
    }

    #[must_use]
    pub fn length(&self, content: u32) -> u32 {
        self.contents.get(at(content)).map_or(0, |content| content.lines)
    }

    #[must_use]
    pub fn marks(&self, content: u32) -> &[Mark] {
        let marks = self.contents.get(at(content)).map(|content| content.marks.clone());
        marks.and_then(|marks| self.marks.get(marks)).unwrap_or_default()
    }

    #[must_use]
    pub fn under(&self, content: u32, line: u32) -> Vec<&str> {
        self.unders(content, &[line]).pop().unwrap_or_default()
    }

    /// The heading paths above lines of a content, in one pass over its headings.
    #[must_use]
    pub fn unders(&self, content: u32, lines: &[u32]) -> Vec<Vec<&str>> {
        let headings = self.marks(content).iter().filter_map(|mark| match mark.block.kind {
            Kind::Heading(level) => Some((level, mark.block.first_line, mark.title.as_str())),
            _ => None,
        });
        paths(headings, lines)
    }

    /// The text of one passage alone, by lines: its first line from where it starts, its last up to where it ends. A
    /// place its content does not hold whole is damaged.
    pub fn passage(&self, io: Io<'_>, place: Place) -> Result<Vec<String>, Failure> {
        let lines = self.lines(io, place.content, place.first_line, place.last_line)?;
        let held = place.last_line.checked_sub(place.first_line).map(|lines| at(lines) + 1);
        if held != Some(lines.len()) {
            return Err(self.container.damaged());
        }
        let count = lines.len();
        let cut = lines.into_iter().enumerate().map(|(number, line)| {
            let start = if number == 0 { at(place.from) } else { 0 };
            let end = if number + 1 == count { at(place.to) } else { line.len() };
            line.get(start..end).map(str::to_owned).ok_or_else(|| self.container.damaged())
        });
        cut.collect()
    }

    pub fn lines(&self, io: Io<'_>, content: u32, first: u32, last: u32) -> Result<Vec<String>, Failure> {
        let frames = self.contents.get(at(content)).map(|content| content.frames.clone());
        let frames = frames.and_then(|frames| self.frames.get(frames)).unwrap_or_default();
        let mut lines = Vec::new();
        for frame in frames.iter().filter(|frame| frame.first_line <= last && first < frame.first_line + frame.lines) {
            let packed = self.container.read(io, "frames", frame.bytes.clone())?;
            let raw = restored(&packed, frame.raw).ok().and_then(|raw| String::from_utf8(raw).ok());
            let text = raw.ok_or_else(|| self.container.damaged())?;
            let wanted =
                (frame.first_line..).zip(text.split('\n')).filter(|(number, _)| (first..=last).contains(number));
            lines.extend(wanted.map(|(_, line)| line.to_owned()));
        }
        Ok(lines)
    }
}

type Parsed = (Vec<Content>, Vec<Frame>, Vec<Mark>);

fn parsed(counts: &[u8], sections: &[Vec<u8>; 2], marks: &[u8]) -> Result<Parsed, Damaged> {
    let mut counts = Reader::new(counts);
    let (contents, frames, marked) = (counts.number()?, counts.number()?, counts.number()?);
    let [listed, index] = sections;
    let mut reader = Reader::new(listed);
    let contents = (0..contents).map(|_| content(&mut reader)).collect::<Result<Vec<_>, _>>()?;
    let mut indexed = Reader::new(index);
    let frames = (0..frames).map(|_| frame(&mut indexed)).collect::<Result<Vec<_>, _>>()?;
    let mut noted = Reader::new(marks);
    let marks = (0..marked).map(|_| mark(&mut noted)).collect::<Result<Vec<_>, _>>()?;
    let whole = reader.is_empty() && indexed.is_empty() && noted.is_empty();
    let within = contents.iter().all(|content| content.frames.end <= frames.len() && content.marks.end <= marks.len());
    if whole && within { Ok((contents, frames, marks)) } else { Err(Damaged) }
}

fn content(reader: &mut Reader<'_>) -> Result<Content, Damaged> {
    let hash = <[u8; 32]>::try_from(reader.raw(32)?).map_err(|_| Damaged)?;
    let lines = reader.small()?;
    let frames = far(reader.number()?)..far(reader.number()?);
    let marks = far(reader.number()?)..far(reader.number()?);
    Ok(Content { hash: ContentHash::from_bytes(hash), lines, frames, marks })
}

fn frame(reader: &mut Reader<'_>) -> Result<Frame, Damaged> {
    let (offset, packed, raw) = (reader.number()?, reader.number()?, reader.number()?);
    let end = offset.checked_add(packed).ok_or(Damaged)?;
    Ok(Frame { bytes: offset..end, raw, first_line: reader.small()?, lines: reader.small()? })
}

fn mark(reader: &mut Reader<'_>) -> Result<Mark, Damaged> {
    let kind = Kind::of(reader.byte()?).ok_or(Damaged)?;
    let block = Block { kind, first_line: reader.small()?, last_line: reader.small()? };
    Ok(Mark { block, title: reader.text()?.to_owned() })
}

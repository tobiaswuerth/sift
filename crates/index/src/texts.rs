use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_core::text::{Block, Heading, Kind, paths};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::frames::restored;
use crate::rows::Place;
use crate::sorted::{HASHES, Sorted};

const CONTENT: u64 = 56;
const FRAMED: u64 = 24;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub bytes: Range<u64>,
    pub raw: u64,
    pub first_line: u32,
    pub lines: u32,
}

impl Frame {
    pub(crate) fn encoded(&self) -> Vec<u8> {
        let mut row = Writer::default();
        row.long(self.bytes.start);
        let packed = self.bytes.end.saturating_sub(self.bytes.start);
        for value in [packed, self.raw, u64::from(self.first_line), u64::from(self.lines)] {
            row.raw(&u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
        }
        row.finish()
    }

    fn decoded(row: &[u8; 24]) -> Result<Self, Damaged> {
        let [low, high, packed, raw, first_line, lines] = *row.as_chunks::<4>().0 else { return Err(Damaged) };
        let start = quad(low, high);
        let end = start.checked_add(u64::from(u32::from_le_bytes(packed))).ok_or(Damaged)?;
        Ok(Self {
            bytes: start..end,
            raw: u64::from(u32::from_le_bytes(raw)),
            first_line: u32::from_le_bytes(first_line),
            lines: u32::from_le_bytes(lines),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub hash: ContentHash,
    pub lines: u32,
    pub frames: Range<u32>,
    pub marks: Range<u64>,
    pub fields: Range<u64>,
}

pub struct Raw {
    pub hash: ContentHash,
    pub lines: u32,
    pub frames: Vec<Frame>,
    pub packed: Vec<u8>,
    pub marks: Vec<u8>,
    pub fields: Vec<u8>,
}

pub struct Mark {
    pub block: Block,
    pub title: String,
}

pub struct Texts {
    pub(crate) container: Arc<Container>,
    pub(crate) count: u32,
    pub(crate) hashes: Sorted<32>,
}

impl Texts {
    #[must_use]
    pub const fn hashes(&self) -> &Sorted<32> {
        &self.hashes
    }

    pub fn open(io: Io<'_>, path: &Path) -> Result<Self, Failure> {
        let container = Arc::new(Container::open(io, path)?);
        let damaged = |Damaged| container.damaged();
        let counts = container.whole(io, "counts")?;
        let mut reader = Reader::new(&counts);
        let (count, frames) = (reader.small().map_err(damaged)?, reader.small().map_err(damaged)?);
        let whole = container.length("contents") == u64::from(count).saturating_add(1).saturating_mul(CONTENT)
            && container.length("frame-index") == u64::from(frames).saturating_mul(FRAMED);
        if !whole {
            return Err(container.damaged());
        }
        let hashes = Sorted::open(io, Arc::clone(&container), HASHES, count)?;
        Ok(Self { container, count, hashes })
    }

    pub fn content(&self, io: Io<'_>, number: u32) -> Result<Option<Content>, Failure> {
        if number >= self.count {
            return Ok(None);
        }
        let start = u64::from(number) * CONTENT;
        let bytes = self.container.read(io, "contents", start..start.saturating_add(2 * CONTENT))?;
        let rows: Vec<ContentRow> = bytes.as_chunks::<56>().0.iter().map(row).collect();
        let (Some(own), Some(next)) = (rows.first(), rows.get(1)) else { return Err(self.container.damaged()) };
        if own.frames > next.frames || own.marks > next.marks || own.fields > next.fields {
            return Err(self.container.damaged());
        }
        let (frames, marks, fields) = (own.frames..next.frames, own.marks..next.marks, own.fields..next.fields);
        Ok(Some(Content { hash: own.hash, lines: own.lines, frames, marks, fields }))
    }

    pub fn marks(&self, io: Io<'_>, content: &Content) -> Result<Vec<Mark>, Failure> {
        let bytes = self.container.read(io, "marks", content.marks.clone())?;
        let mut reader = Reader::new(&bytes);
        let mut marks = Vec::new();
        let mut end = 0_u32;
        while !reader.is_empty() {
            let held = mark(&mut reader).map_err(|Damaged| self.container.damaged())?;
            let block = held.block;
            let ordered = block.first_line > end && block.first_line <= block.last_line;
            let inside = block.last_line <= content.lines;
            if !ordered || !inside {
                return Err(self.container.damaged());
            }
            end = block.last_line;
            marks.push(held);
        }
        Ok(marks)
    }

    pub fn fields(&self, io: Io<'_>, content: &Content) -> Result<Vec<FieldValue>, Failure> {
        let bytes = self.container.read(io, "fields", content.fields.clone())?;
        let mut reader = Reader::new(&bytes);
        let mut fields = Vec::new();
        while !reader.is_empty() {
            let field = reader
                .text()
                .and_then(|name| Ok(FieldValue { name: name.to_owned(), value: reader.text()?.to_owned() }));
            fields.push(field.map_err(|Damaged| self.container.damaged())?);
        }
        Ok(fields)
    }

    pub fn under(&self, io: Io<'_>, content: u32, line: u32) -> Result<Vec<String>, Failure> {
        Ok(self.unders(io, content, &[line])?.pop().unwrap_or_default())
    }

    pub fn unders(&self, io: Io<'_>, content: u32, lines: &[u32]) -> Result<Vec<Vec<String>>, Failure> {
        let content = self.content(io, content)?.ok_or_else(|| self.container.damaged())?;
        let marks = self.marks(io, &content)?;
        let headings = marks.iter().filter_map(|mark| match mark.block.kind {
            Kind::Heading(level) => Some(Heading { level, line: mark.block.first_line, title: mark.title.as_str() }),
            Kind::Paragraph | Kind::Code | Kind::Item | Kind::Table => None,
        });
        let found = paths(headings, lines);
        Ok(found.into_iter().map(|path| path.into_iter().map(str::to_owned).collect()).collect())
    }

    pub fn passage(&self, io: Io<'_>, place: Place) -> Result<Vec<String>, Failure> {
        let held = self.lines(io, place.content, place.first_line, place.last_line)?;
        let wanted = place.last_line.checked_sub(place.first_line).map(|span| at(span).saturating_add(1));
        if wanted != Some(held.len()) {
            return Err(self.container.damaged());
        }
        let count = held.len();
        let cut = held.into_iter().enumerate().map(|(number, line)| {
            let start = if number == 0 { at(place.from) } else { 0 };
            let end = if number.saturating_add(1) == count { at(place.to) } else { line.len() };
            line.get(start..end).map(str::to_owned).ok_or_else(|| self.container.damaged())
        });
        cut.collect()
    }

    pub fn lines(&self, io: Io<'_>, content: u32, first: u32, last: u32) -> Result<Vec<String>, Failure> {
        let Some(content) = self.content(io, content)? else { return Ok(Vec::new()) };
        let mut lines = Vec::new();
        let frames = frames(&self.container, io, &content)?;
        for frame in frames
            .iter()
            .filter(|frame| frame.first_line <= last && first < frame.first_line.saturating_add(frame.lines))
        {
            let packed = self.container.read(io, "frames", frame.bytes.clone())?;
            let text = unpacked(&packed, frame.raw).map_err(|Damaged| self.container.damaged())?;
            let wanted =
                (frame.first_line..).zip(text.split('\n')).filter(|(number, _)| (first..=last).contains(number));
            lines.extend(wanted.map(|(_, line)| line.to_owned()));
        }
        Ok(lines)
    }

    pub fn raw(&self, io: Io<'_>, number: u32) -> Result<Raw, Failure> {
        let content = self.content(io, number)?.ok_or_else(|| self.container.damaged())?;
        let frames = frames(&self.container, io, &content)?;
        let span = frames.first().map_or(0, |first| first.bytes.start)..frames.last().map_or(0, |last| last.bytes.end);
        let joined = frames.windows(2).all(|pair| matches!(pair, [one, next] if one.bytes.end == next.bytes.start));
        if !joined {
            return Err(self.container.damaged());
        }
        let packed = self.container.read(io, "frames", span)?;
        let marks = self.container.read(io, "marks", content.marks.clone())?;
        let fields = self.container.read(io, "fields", content.fields.clone())?;
        Ok(Raw { hash: content.hash, lines: content.lines, frames, packed, marks, fields })
    }
}

fn frames(container: &Container, io: Io<'_>, content: &Content) -> Result<Vec<Frame>, Failure> {
    let rows =
        u64::from(content.frames.start).saturating_mul(FRAMED)..u64::from(content.frames.end).saturating_mul(FRAMED);
    let bytes = container.read(io, "frame-index", rows)?;
    let decoded = bytes.as_chunks::<24>().0.iter().map(Frame::decoded).collect::<Result<Vec<Frame>, Damaged>>();
    let decoded = decoded.map_err(|Damaged| container.damaged())?;
    let mut next = 1_u32;
    for frame in &decoded {
        if frame.lines == 0 || frame.first_line != next {
            return Err(container.damaged());
        }
        next = next.checked_add(frame.lines).ok_or_else(|| container.damaged())?;
    }
    if next.saturating_sub(1) == content.lines { Ok(decoded) } else { Err(container.damaged()) }
}

struct ContentRow {
    hash: ContentHash,
    lines: u32,
    frames: u32,
    marks: u64,
    fields: u64,
}

fn unpacked(packed: &[u8], raw: u64) -> Result<String, Damaged> {
    Ok(std::str::from_utf8(&restored(packed, raw)?)?.to_owned())
}

fn quad(low: [u8; 4], high: [u8; 4]) -> u64 {
    u64::from(u32::from_le_bytes(low)) | (u64::from(u32::from_le_bytes(high)) << 32)
}

fn word(row: &[u8; 56], place: usize) -> [u8; 4] {
    std::array::from_fn(|byte| row.get(place.saturating_mul(4).saturating_add(byte)).copied().unwrap_or_default())
}

fn row(row: &[u8; 56]) -> ContentRow {
    let hash = std::array::from_fn(|place| row.get(place).copied().unwrap_or_default());
    ContentRow {
        hash: ContentHash::from_bytes(hash),
        lines: u32::from_le_bytes(word(row, 8)),
        frames: u32::from_le_bytes(word(row, 9)),
        marks: quad(word(row, 10), word(row, 11)),
        fields: quad(word(row, 12), word(row, 13)),
    }
}

fn mark(reader: &mut Reader<'_>) -> Result<Mark, Damaged> {
    let kind = Kind::of(reader.byte()?).ok_or(Damaged)?;
    let block = Block { kind, first_line: reader.small()?, last_line: reader.small()? };
    Ok(Mark { block, title: reader.text()?.to_owned() })
}

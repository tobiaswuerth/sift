mod rows;
mod legacy;

use std::collections::VecDeque;
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

use sift_core::fields::FieldValue;
use sift_core::hash::{ContentHash, checksum};
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::place;
use sift_core::text::{Block, Heading, Kind, paths};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::frames::{MOST_FRAME, restored};
use crate::rows::Span;
use crate::sorted::{HASHES, Sorted};

use self::rows::{content_of, read_rows};

pub(crate) const CONTENT: u64 = 60;
pub(crate) const FRAMED: u64 = 24;
pub(crate) const TEXT_VERSION: u8 = 4;
const PLACED_VERSION: u8 = 3;
const SPANNING_VERSION: u8 = 2;
pub(crate) const MARKED_CLEAR: u8 = 0;
pub(crate) const MARKED_SET: u8 = 1;
const LEGACY_CONTENT: u64 = 56;
const LEGACY_FRAMED: u64 = 24;
pub const MOST_CACHED_FRAMES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TextLayout {
    Legacy,
    Spanning,
    Placed,
    Marked,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub bytes: Range<u64>,
    pub raw: u64,
    pub checksum: u64,
}

impl Frame {
    pub(crate) fn encoded(&self) -> Vec<u8> {
        let mut row = Writer::default();
        row.long(self.bytes.start);
        let packed = self.bytes.end.saturating_sub(self.bytes.start);
        for value in [packed, self.raw] {
            row.raw(&u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
        }
        row.long(self.checksum);
        row.finish()
    }

    fn decoded(row: &[u8; 24]) -> Result<Self, Damaged> {
        let [low, high, packed, raw, low_sum, high_sum] = *row.as_chunks::<4>().0 else { return Err(Damaged) };
        let start = quad(low, high);
        let end = start.checked_add(u64::from(u32::from_le_bytes(packed))).ok_or(Damaged)?;
        let raw = u64::from(u32::from_le_bytes(raw));
        if u32::from_le_bytes(packed) == 0 || raw > MOST_FRAME {
            return Err(Damaged);
        }
        Ok(Self { bytes: start..end, raw, checksum: quad(low_sum, high_sum) })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub hash: ContentHash,
    pub lines: u32,
    pub frames: Range<u32>,
    pub frame: u32,
    pub offset: u32,
    pub marks: Range<u64>,
    pub fields: Range<u64>,
}

pub struct Raw {
    pub hash: ContentHash,
    pub lines: u32,
    pub text: String,
    pub marks: Vec<Mark>,
    pub fields: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub block: Block,
    pub title: String,
}

pub struct Texts {
    pub(crate) container: Arc<Container>,
    pub(crate) count: u32,
    pub(crate) hashes: Sorted<32>,
    layout: TextLayout,
    frames: u32,
    cached: Mutex<VecDeque<CachedFrame>>,
}

struct CachedFrame {
    frame: Frame,
    text: String,
}

struct TextTally {
    layout: TextLayout,
    count: u32,
    frames: u32,
}

struct FrameCursor {
    frame: u32,
    offset: usize,
    previous: Option<u64>,
}

impl Texts {
    #[must_use]
    pub const fn hashes(&self) -> &Sorted<32> {
        &self.hashes
    }

    pub fn open(io: Io<'_>, path: &Path) -> Result<Self, Failure> {
        let container = Arc::new(Container::open(io, path)?);
        let counts = container.whole(io, "counts")?;
        let tally = tallied(&container, &counts)?;
        let hashes = Sorted::open(io, Arc::clone(&container), HASHES, tally.count)?;
        let cached = Mutex::default();
        Ok(Self { container, count: tally.count, hashes, layout: tally.layout, frames: tally.frames, cached })
    }

    pub fn content(&self, io: Io<'_>, number: u32) -> Result<Option<Content>, Failure> {
        if number >= self.count {
            return Ok(None);
        }
        let rows = read_rows(&self.container, self.layout, io, number)?;
        match content_of(self.layout, &rows) {
            Ok(content) => Ok(Some(content)),
            Err(Damaged) => Err(self.container.damaged()),
        }
    }

    pub fn marks(&self, io: Io<'_>, content: &Content) -> Result<Vec<Mark>, Failure> {
        let bytes = self.container.read(io, "marks", content.marks.clone())?;
        let mut reader = Reader::new(&bytes);
        let mut marks = Vec::new();
        let mut end = 0_u32;
        while !reader.is_empty() {
            let held = mark(&mut reader, self.layout).map_err(|Damaged| self.container.damaged())?;
            let (first_line, last_line) = (held.block.first_line, held.block.last_line);
            let ordered = first_line > end && first_line <= last_line;
            let inside = last_line <= content.lines;
            if !ordered || !inside {
                return Err(self.container.damaged());
            }
            end = last_line;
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

    pub fn passage(&self, io: Io<'_>, span: Span) -> Result<Vec<String>, Failure> {
        let held = self.lines(io, span.content, span.first_line, span.last_line)?;
        let wanted = span.last_line.checked_sub(span.first_line).map(|span| at(span).saturating_add(1));
        if wanted != Some(held.len()) {
            return Err(self.container.damaged());
        }
        let count = held.len();
        let cut = held.into_iter().enumerate().map(|(number, line)| {
            let start = if number == 0 { at(span.from) } else { 0 };
            let end = if number.saturating_add(1) == count { at(span.to) } else { line.len() };
            line.get(start..end).map(str::to_owned).ok_or_else(|| self.container.damaged())
        });
        cut.collect()
    }

    pub fn lines(&self, io: Io<'_>, content: u32, first: u32, last: u32) -> Result<Vec<String>, Failure> {
        let Some(content) = self.content(io, content)? else { return Ok(Vec::new()) };
        match self.layout {
            TextLayout::Legacy => legacy::lines(&self.container, io, &content, first, last),
            TextLayout::Spanning | TextLayout::Placed | TextLayout::Marked => {
                spanning_lines(self, io, &content, first, last)
            }
        }
    }

    pub fn raw(&self, io: Io<'_>, number: u32) -> Result<Raw, Failure> {
        let content = self.content(io, number)?.ok_or_else(|| self.container.damaged())?;
        let text = match self.layout {
            TextLayout::Legacy => legacy::text(&self.container, io, &content)?,
            TextLayout::Spanning | TextLayout::Placed | TextLayout::Marked => spanning_text(self, io, &content)?,
        };
        let marks = self.marks(io, &content)?;
        let fields = self.container.read(io, "fields", content.fields.clone())?;
        Ok(Raw { hash: content.hash, lines: content.lines, text, marks, fields })
    }
}

fn tallied(container: &Container, bytes: &[u8]) -> Result<TextTally, Failure> {
    let mut reader = Reader::new(bytes);
    let count = reader.small().map_err(|Damaged| container.damaged())?;
    let frames = reader.small().map_err(|Damaged| container.damaged())?;
    let layout = if reader.is_empty() {
        Some(TextLayout::Legacy)
    } else {
        let version = reader.byte().map_err(|Damaged| container.damaged())?;
        let known = match version {
            TEXT_VERSION => Some(TextLayout::Marked),
            PLACED_VERSION => Some(TextLayout::Placed),
            SPANNING_VERSION => Some(TextLayout::Spanning),
            _ => None,
        };
        known.filter(|_| reader.is_empty())
    };
    let Some(layout) = layout else { return Err(container.damaged()) };
    let (row, item) = match layout {
        TextLayout::Legacy => (LEGACY_CONTENT, LEGACY_FRAMED),
        TextLayout::Spanning | TextLayout::Placed | TextLayout::Marked => (CONTENT, FRAMED),
    };
    let whole = container.length("contents") == u64::from(count).saturating_add(1).saturating_mul(row)
        && container.length("frame-index") == u64::from(frames).saturating_mul(item);
    if whole { Ok(TextTally { layout, count, frames }) } else { Err(container.damaged()) }
}

fn spanning_lines(texts: &Texts, io: Io<'_>, content: &Content, first: u32, last: u32) -> Result<Vec<String>, Failure> {
    if content.lines == 0 || first > content.lines || first > last {
        return Ok(Vec::new());
    }
    let last = last.min(content.lines);
    let mut cursor = FrameCursor { frame: content.frame, offset: at(content.offset), previous: None };
    let mut number = 1_u32;
    let mut lines = Vec::new();
    while number <= last {
        let frame = frame_at(&texts.container, io, texts.frames, cursor.frame)?;
        if cursor.previous.is_some_and(|end| end != frame.bytes.start) {
            return Err(texts.container.damaged());
        }
        cursor.previous = Some(frame.bytes.end);
        let start = (cursor.frame == content.frame).then_some(cursor.offset);
        let slice = frame_piece(texts, io, &frame, start)?;
        for line in slice.split('\n') {
            if number >= first {
                lines.push(line.to_owned());
            }
            number = number.checked_add(1).ok_or_else(|| texts.container.damaged())?;
            if number > last {
                break;
            }
        }
        cursor.frame = cursor.frame.checked_add(1).ok_or_else(|| texts.container.damaged())?;
        cursor.offset = 0;
    }
    Ok(lines)
}

fn frame_piece(texts: &Texts, io: Io<'_>, frame: &Frame, start: Option<usize>) -> Result<String, Failure> {
    if let Some(found) = locked(&texts.cached).iter().find(|cached| cached.frame == *frame) {
        return piece(&found.text, start, &texts.container);
    }
    let packed = texts.container.read(io, "frames", frame.bytes.clone())?;
    if checksum(&packed) != frame.checksum {
        return Err(texts.container.damaged());
    }
    let decoded = restored(&packed, frame.raw).map_err(|Damaged| texts.container.damaged())?;
    let text = String::from_utf8(decoded).map_err(|_error| texts.container.damaged())?;
    let mut cached = locked(&texts.cached);
    if cached.len() >= MOST_CACHED_FRAMES {
        cached.pop_front();
    }
    cached.push_back(CachedFrame { frame: frame.clone(), text: text.clone() });
    drop(cached);
    piece(&text, start, &texts.container)
}

fn piece(raw: &str, start: Option<usize>, container: &Container) -> Result<String, Failure> {
    if let Some(offset) = start {
        if offset > raw.len() || (offset == raw.len() && offset > 0) {
            return Err(container.damaged());
        }
        if offset > 0 && raw.as_bytes().get(offset.saturating_sub(1)) != Some(&b'\n') {
            return Err(container.damaged());
        }
    }
    let offset = start.unwrap_or(0);
    let slice = raw.get(offset..).ok_or_else(|| container.damaged())?;
    Ok(slice.to_owned())
}

fn spanning_text(texts: &Texts, io: Io<'_>, content: &Content) -> Result<String, Failure> {
    Ok(spanning_lines(texts, io, content, 1, content.lines)?.join("\n"))
}

fn frame_at(container: &Container, io: Io<'_>, total: u32, number: u32) -> Result<Frame, Failure> {
    if number >= total {
        return Err(container.damaged());
    }
    let start = u64::from(number).saturating_mul(FRAMED);
    let bytes = container.read(io, "frame-index", start..start.saturating_add(FRAMED))?;
    let row = bytes.first_chunk::<24>().ok_or_else(|| container.damaged())?;
    let frame = Frame::decoded(row).map_err(|Damaged| container.damaged())?;
    let whole = container.length("frames");
    if (number == 0 && frame.bytes.start != 0) || frame.bytes.end > whole {
        return Err(container.damaged());
    }
    if number.checked_add(1) == Some(total) && frame.bytes.end != whole {
        return Err(container.damaged());
    }
    Ok(frame)
}

fn quad(low: [u8; 4], high: [u8; 4]) -> u64 {
    u64::from(u32::from_le_bytes(low)) | (u64::from(u32::from_le_bytes(high)) << 32)
}

fn mark(reader: &mut Reader<'_>, layout: TextLayout) -> Result<Mark, Damaged> {
    let kind = Kind::of(reader.byte()?).ok_or(Damaged)?;
    let first_line = reader.small()?;
    let last_line = reader.small()?;
    let title = reader.text()?.to_owned();
    let place = if matches!(layout, TextLayout::Placed | TextLayout::Marked) { place::read(reader)? } else { None };
    let marked = if matches!(layout, TextLayout::Marked) { marked_of(reader)? } else { false };
    Ok(Mark { block: Block { kind, first_line, last_line, place, marked }, title })
}

fn marked_of(reader: &mut Reader<'_>) -> Result<bool, Damaged> {
    match reader.byte()? {
        MARKED_CLEAR => Ok(false),
        MARKED_SET => Ok(true),
        _ => Err(Damaged),
    }
}

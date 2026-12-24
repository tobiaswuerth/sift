use std::collections::{BTreeMap, VecDeque};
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

use crate::contents::{CONTENT, Content, content_of, quad, read_rows};
use crate::frames::restored;
use crate::rows::Span;
use crate::sorted::{HASHES, Sorted};

pub(crate) const FRAMED: u64 = 24;
pub(crate) const TEXT_VERSION: u8 = 4;
pub(crate) const MARKED_CLEAR: u8 = 0;
pub(crate) const MARKED_SET: u8 = 1;
pub const MOST_CACHED_BYTES: usize = 512 << 10;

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
        Ok(Self { bytes: start..end, raw, checksum: quad(low_sum, high_sum) })
    }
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
    frames: u32,
    cached: Mutex<VecDeque<CachedFrame>>,
    starts: Mutex<BTreeMap<FrameStart, u32>>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct FrameStart {
    first_frame: u32,
    offset: u32,
    line: u32,
}

impl FrameStart {
    const fn of(content: &Content, line: u32) -> Self {
        Self { first_frame: content.frame, offset: content.offset, line }
    }
}

struct CachedFrame {
    frame: Frame,
    text: String,
}

struct TextTally {
    count: u32,
    frames: u32,
}

struct FrameCursor {
    frame: u32,
    line: u32,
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
        let (cached, starts) = (Mutex::default(), Mutex::default());
        Ok(Self { container, count: tally.count, hashes, frames: tally.frames, cached, starts })
    }

    pub fn content(&self, io: Io<'_>, number: u32) -> Result<Option<Content>, Failure> {
        if number >= self.count {
            return Ok(None);
        }
        let rows = read_rows(&self.container, io, number)?;
        match content_of(&rows) {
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
            let held = mark(&mut reader).map_err(|Damaged| self.container.damaged())?;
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
        spanning_lines(self, io, &content, first, last)
    }

    pub fn raw(&self, io: Io<'_>, number: u32) -> Result<Raw, Failure> {
        let content = self.content(io, number)?.ok_or_else(|| self.container.damaged())?;
        let text = spanning_text(self, io, &content)?;
        let marks = self.marks(io, &content)?;
        let fields = self.container.read(io, "fields", content.fields.clone())?;
        Ok(Raw { hash: content.hash, lines: content.lines, text, marks, fields })
    }
}

fn tallied(container: &Container, bytes: &[u8]) -> Result<TextTally, Failure> {
    let mut reader = Reader::new(bytes);
    let count = reader.small().map_err(|Damaged| container.damaged())?;
    let frames = reader.small().map_err(|Damaged| container.damaged())?;
    let version = reader.byte().map_err(|Damaged| container.damaged())?;
    let layout = version == TEXT_VERSION && reader.is_empty();
    let whole = layout
        && container.length("contents") == u64::from(count).saturating_add(1).saturating_mul(CONTENT)
        && container.length("frame-index") == u64::from(frames).saturating_mul(FRAMED);
    if whole { Ok(TextTally { count, frames }) } else { Err(container.damaged()) }
}

fn spanning_lines(texts: &Texts, io: Io<'_>, content: &Content, first: u32, last: u32) -> Result<Vec<String>, Failure> {
    if first > content.lines || first > last {
        return Ok(Vec::new());
    }
    let last = last.min(content.lines);
    let mut cursor = nearest_start(texts, content, first);
    let mut number = cursor.line;
    let mut lines = Vec::new();
    while number <= last {
        let frame = frame_at(&texts.container, io, texts.frames, cursor.frame)?;
        if cursor.previous.is_some_and(|end| end != frame.bytes.start) {
            return Err(texts.container.damaged());
        }
        cursor.previous = Some(frame.bytes.end);
        let start = (cursor.frame == content.frame).then_some(at(content.offset));
        let slice = frame_piece(texts, io, &frame, start)?;
        for line in slice.split('\n') {
            if number >= first {
                lines.push(line.to_owned());
            }
            number = number.saturating_add(1);
            if number > last {
                break;
            }
        }
        cursor.frame = cursor.frame.saturating_add(1);
        if number <= last {
            locked(&texts.starts).insert(FrameStart::of(content, number), cursor.frame);
        }
    }
    Ok(lines)
}

fn nearest_start(texts: &Texts, content: &Content, first: u32) -> FrameCursor {
    let known = locked(&texts.starts);
    let before = known.range(FrameStart::of(content, 0)..=FrameStart::of(content, first)).next_back();
    let begun = FrameCursor { frame: content.frame, line: 1, previous: None };
    before.map_or(begun, |(start, frame)| FrameCursor { frame: *frame, line: start.line, previous: None })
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
    let read = piece(&text, start, &texts.container);
    keep(&mut locked(&texts.cached), CachedFrame { frame: frame.clone(), text }, MOST_CACHED_BYTES);
    read
}

fn keep(cached: &mut VecDeque<CachedFrame>, read: CachedFrame, most: usize) {
    let Some(room) = most.checked_sub(read.text.len()) else { return };
    let mut held: usize = cached.iter().map(|frame| frame.text.len()).sum();
    while held > room {
        held = held.saturating_sub(cached.pop_front().map_or(held, |first| first.text.len()));
    }
    cached.push_back(read);
}

fn piece(raw: &str, start: Option<usize>, container: &Container) -> Result<String, Failure> {
    let offset = start.unwrap_or(0);
    let begins_a_line = offset.checked_sub(1).is_none_or(|before| raw.as_bytes().get(before) == Some(&b'\n'));
    if !begins_a_line {
        return Err(container.damaged());
    }
    Ok(raw.get(offset..).unwrap_or_default().to_owned())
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
    let row = bytes.first_chunk::<24>().unwrap_or(&[0_u8; 24]);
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

fn mark(reader: &mut Reader<'_>) -> Result<Mark, Damaged> {
    let kind = Kind::of(reader.byte()?).ok_or(Damaged)?;
    let first_line = reader.small()?;
    let last_line = reader.small()?;
    let title = reader.text()?.to_owned();
    let place = place::read(reader)?;
    let marked = marked_of(reader)?;
    Ok(Mark { block: Block { kind, first_line, last_line, place, marked }, title })
}

fn marked_of(reader: &mut Reader<'_>) -> Result<bool, Damaged> {
    match reader.byte()? {
        MARKED_CLEAR => Ok(false),
        MARKED_SET => Ok(true),
        _ => Err(Damaged),
    }
}

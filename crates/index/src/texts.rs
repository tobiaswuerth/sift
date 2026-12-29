use std::path::Path;
use std::sync::Arc;

use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::place;
use sift_core::text::{Block, Heading, Kind, paths};
use sift_core::wire::{Damaged, Reader};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::contents::{CONTENT, Content, content_of, read_rows};
use crate::framed::{FRAMED, Framed};
use crate::rows::Span;
use crate::sorted::{HASHES, Sorted};

pub(crate) const TEXT_VERSION: u8 = 5;
pub(crate) const MARKED_CLEAR: u8 = 0;
pub(crate) const MARKED_SET: u8 = 1;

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
    framed: Framed,
}

struct TextTally {
    count: u32,
    frames: u32,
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
        let framed = Framed::new(Arc::clone(&container), tally.frames);
        Ok(Self { container, count: tally.count, hashes, framed })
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
        Ok(paths(headings, lines))
    }

    pub fn lines(&self, io: Io<'_>, content: u32, first: u32, last: u32) -> Result<Vec<String>, Failure> {
        let content = self.content(io, content)?.ok_or_else(|| self.container.damaged())?;
        let (wanted, mut lines) = (first.max(1)..=last.min(content.lines), Vec::new());
        if !wanted.is_empty() {
            self.framed.reader(io, &content).read(wanted, &mut |_, line| {
                lines.push(line.to_owned());
                Ok(())
            })?;
        }
        Ok(lines)
    }

    pub fn raw(&self, io: Io<'_>, number: u32) -> Result<Raw, Failure> {
        let content = self.content(io, number)?.ok_or_else(|| self.container.damaged())?;
        let text = self.lines(io, number, 1, content.lines)?.join("\n");
        let marks = self.marks(io, &content)?;
        let fields = self.container.read(io, "fields", content.fields.clone())?;
        Ok(Raw { hash: content.hash, lines: content.lines, text, marks, fields })
    }
}

pub fn passages(texts: &Texts, io: Io<'_>, spans: &[Span]) -> Result<Vec<String>, Failure> {
    let (mut cut, mut near) = (Vec::with_capacity(spans.len()), None);
    for run in spans.chunk_by(|one, next| one.content == next.content) {
        let number = run.first().map_or(0, |span| span.content);
        let content = texts.content(io, number)?.ok_or_else(|| texts.container.damaged())?;
        let mut reader = texts.framed.reader(io, &content).after(near.take());
        for span in run {
            cut.push(reader.cut(span)?);
        }
        near = reader.left();
    }
    Ok(cut)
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

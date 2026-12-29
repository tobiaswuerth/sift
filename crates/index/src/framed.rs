use std::collections::VecDeque;
use std::ops::{Range, RangeInclusive};
use std::sync::{Arc, Mutex};

use sift_core::hash::checksum;
use sift_core::held::locked;
use sift_core::num::at;
use sift_core::wire::{Damaged, Writer};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::contents::{Content, quad};
use crate::frames::restored;
use crate::rows::Span;

pub(crate) const FRAMED: u64 = 28;
pub const MOST_CACHED_BYTES: usize = 512 << 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub bytes: Range<u64>,
    pub raw: u64,
    pub checksum: u64,
    pub first_line: u32,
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
        row.raw(&self.first_line.to_le_bytes());
        row.finish()
    }

    fn decoded(row: &[u8]) -> Result<Self, Damaged> {
        let [low, high, packed, raw, low_sum, high_sum, line] = *row.as_chunks::<4>().0 else { return Err(Damaged) };
        let start = quad(low, high);
        let end = start.checked_add(u64::from(u32::from_le_bytes(packed))).ok_or(Damaged)?;
        let raw = u64::from(u32::from_le_bytes(raw));
        let checksum = quad(low_sum, high_sum);
        Ok(Self { bytes: start..end, raw, checksum, first_line: u32::from_le_bytes(line) })
    }
}

pub(crate) struct CachedFrame {
    number: u32,
    text: Arc<str>,
}

pub(crate) struct Framed {
    container: Arc<Container>,
    frames: u32,
    cached: Mutex<VecDeque<CachedFrame>>,
}

impl Framed {
    pub(crate) fn new(container: Arc<Container>, frames: u32) -> Self {
        Self { container, frames, cached: Mutex::default() }
    }

    pub(crate) const fn reader<'a>(&'a self, io: Io<'a>, content: &'a Content) -> LineReader<'a> {
        LineReader { framed: self, io, content, near: None, reached: None }
    }

    fn frame(&self, io: Io<'_>, number: u32) -> Result<Frame, Failure> {
        if number >= self.frames {
            return Err(self.container.damaged());
        }
        let start = u64::from(number).saturating_mul(FRAMED);
        let row = self.container.read(io, "frame-index", start..start.saturating_add(FRAMED))?;
        let frame = Frame::decoded(&row).map_err(|Damaged| self.container.damaged())?;
        let whole = self.container.length("frames");
        if (number == 0 && frame.bytes.start != 0) || frame.bytes.end > whole {
            return Err(self.container.damaged());
        }
        if number.checked_add(1) == Some(self.frames) && frame.bytes.end != whole {
            return Err(self.container.damaged());
        }
        Ok(frame)
    }

    fn text(&self, io: Io<'_>, number: u32, frame: &Frame) -> Result<Arc<str>, Failure> {
        if let Some(found) = locked(&self.cached).iter().find(|cached| cached.number == number) {
            return Ok(Arc::clone(&found.text));
        }
        let packed = self.container.read(io, "frames", frame.bytes.clone())?;
        if checksum(&packed) != frame.checksum {
            return Err(self.container.damaged());
        }
        let decoded = restored(&packed, frame.raw).map_err(|Damaged| self.container.damaged())?;
        let text: Arc<str> = String::from_utf8(decoded).map_err(|_error| self.container.damaged())?.into();
        keep(&mut locked(&self.cached), CachedFrame { number, text: Arc::clone(&text) }, MOST_CACHED_BYTES);
        Ok(text)
    }
}

fn keep(cached: &mut VecDeque<CachedFrame>, read: CachedFrame, most: usize) {
    let mut held = cached.iter().map(|frame| frame.text.len()).fold(read.text.len(), usize::saturating_add);
    while held > most {
        let Some(first) = cached.pop_front() else { break };
        held = held.saturating_sub(first.text.len());
    }
    cached.push_back(read);
}

#[derive(Clone)]
struct ReachedLine {
    frame: u32,
    text: Arc<str>,
    number: u32,
    held: Range<usize>,
}

impl ReachedLine {
    fn within(text: &str, start: usize) -> Range<usize> {
        let rest = text.get(start..).unwrap_or_default();
        start..start.saturating_add(rest.find('\n').unwrap_or(rest.len()))
    }

    fn text(&self) -> &str {
        self.text.get(self.held.clone()).unwrap_or_default()
    }

    fn onward(mut self, number: u32) -> Option<Self> {
        while self.number < number {
            let start = self.held.end.checked_add(1).filter(|start| *start <= self.text.len())?;
            self.held = Self::within(&self.text, start);
            self.number = self.number.saturating_add(1);
        }
        Some(self)
    }
}

pub(crate) struct LineReader<'a> {
    framed: &'a Framed,
    io: Io<'a>,
    content: &'a Content,
    near: Option<CachedFrame>,
    reached: Option<ReachedLine>,
}

impl LineReader<'_> {
    pub(crate) fn after(self, near: Option<CachedFrame>) -> Self {
        Self { near, ..self }
    }

    pub(crate) fn left(self) -> Option<CachedFrame> {
        self.reached.map(|line| CachedFrame { number: line.frame, text: line.text })
    }

    pub(crate) fn cut(&mut self, span: &Span) -> Result<String, Failure> {
        let Span { first_line: first, last_line: last, .. } = *span;
        if !(1..=last).contains(&first) || last > self.content.lines {
            return Err(self.framed.container.damaged());
        }
        let mut text = String::new();
        self.read(first..=last, &mut |number, line| {
            let from = if number == first { at(span.from) } else { 0 };
            let to = if number == last { at(span.to) } else { line.len() };
            if number > first {
                text.push('\n');
            }
            text.push_str(line.get(from..to).ok_or(Damaged)?);
            Ok(())
        })?;
        Ok(text)
    }

    pub(crate) fn read(
        &mut self,
        lines: RangeInclusive<u32>,
        visit: &mut dyn FnMut(u32, &str) -> Result<(), Damaged>,
    ) -> Result<(), Failure> {
        let mut line = self.found(*lines.start())?;
        self.reached = Some(line.clone());
        loop {
            visit(line.number, line.text()).map_err(|Damaged| self.framed.container.damaged())?;
            if line.number >= *lines.end() {
                return Ok(());
            }
            line = self.following(line)?;
        }
    }

    fn found(&mut self, number: u32) -> Result<ReachedLine, Failure> {
        let near = self.reached.take().filter(|line| line.number <= number).and_then(|line| line.onward(number));
        if let Some(line) = near {
            return Ok(line);
        }
        let begun = self.begun(self.holding(number)?)?;
        begun.onward(number).ok_or_else(|| self.framed.container.damaged())
    }

    fn following(&self, line: ReachedLine) -> Result<ReachedLine, Failure> {
        let (frame, number) = (line.frame.saturating_add(1), line.number.saturating_add(1));
        if let Some(next) = line.onward(number) {
            return Ok(next);
        }
        let next = self.begun(frame)?;
        if next.number == number { Ok(next) } else { Err(self.framed.container.damaged()) }
    }

    fn holding(&self, number: u32) -> Result<u32, Failure> {
        let (mut low, mut high) = (self.content.frame, self.content.last_frame);
        let (mut below, mut above) = (1, self.content.lines.saturating_add(1));
        while low < high {
            let middle = high.saturating_sub(high.saturating_sub(low) / 2);
            let first_line = self.framed.frame(self.io, middle)?.first_line;
            if first_line <= below || first_line >= above {
                return Err(self.framed.container.damaged());
            }
            if first_line <= number {
                (low, below) = (middle, first_line);
            } else {
                (high, above) = (middle.saturating_sub(1), first_line);
            }
        }
        Ok(low)
    }

    fn begun(&self, number: u32) -> Result<ReachedLine, Failure> {
        let frame = self.framed.frame(self.io, number)?;
        let near = self.near.as_ref().filter(|near| near.number == number).map(|near| Arc::clone(&near.text));
        let text = near.map_or_else(|| self.framed.text(self.io, number, &frame), Ok)?;
        let own = number == self.content.frame;
        let (first, start) = if own { (1, at(self.content.offset)) } else { (frame.first_line, 0) };
        let begins_a_line = start.checked_sub(1).is_none_or(|before| text.as_bytes().get(before) == Some(&b'\n'));
        if !begins_a_line {
            return Err(self.framed.container.damaged());
        }
        let held = ReachedLine::within(&text, start);
        Ok(ReachedLine { frame: number, text, number: first, held })
    }
}

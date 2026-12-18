use sift_core::hash::ContentHash;
use sift_core::num::wide;
use sift_core::text::{Converted, Kind};
use sift_core::time::Deadline;
use sift_core::wire::Writer;
use sift_store::container::Packer;
use sift_store::failure::Failure;
use sift_store::files::Draft;
use sift_store::spool::Spool;

use crate::frames::squeezed;
use crate::sorted::{HASHES, Ordered};
use crate::texts::{Frame, Raw};

const FRAME: usize = 32 << 10;

pub struct TextWriter<'a> {
    packer: Packer,
    contents: Spool<'a>,
    index: Spool<'a>,
    marks: Spool<'a>,
    fields: Spool<'a>,
    deadline: Deadline,
    count: u32,
    frames: u32,
}

impl<'a> TextWriter<'a> {
    pub fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 4], deadline: Deadline) -> Result<Self, Failure> {
        let packer = Packer::begin(draft, "frames")?;
        let [contents, index, marks, fields] = spools;
        Ok(Self { packer, contents, index, marks, fields, deadline, count: 0, frames: 0 })
    }

    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    pub fn add(
        &mut self,
        hash: &ContentHash,
        converted: &Converted,
        fields: &[(String, String)],
    ) -> Result<(), Failure> {
        self.enter(hash, converted.lines())?;
        self.count += 1;
        let mut line = 1;
        while line <= converted.lines() {
            let mut last = line;
            while last < converted.lines() && converted.start(last + 1) - converted.start(line) < FRAME {
                last += 1;
            }
            let raw = converted.span(line, last).as_bytes();
            let packed = squeezed(raw);
            let start = self.packer.written();
            let frame = Frame {
                bytes: start..start + wide(packed.len()),
                raw: wide(raw.len()),
                first_line: line,
                lines: last - line + 1,
            };
            self.index.append(&frame.encoded())?;
            self.packer.write(&packed)?;
            self.frames += 1;
            line = last + 1;
        }
        let mut marks = Writer::default();
        for block in converted.blocks() {
            marks.byte(block.kind.tag());
            marks.number(u64::from(block.first_line));
            marks.number(u64::from(block.last_line));
            marks.text(if matches!(block.kind, Kind::Heading(_)) { converted.title(block) } else { "" });
        }
        self.marks.append(&marks.finish())?;
        let mut held = Writer::default();
        for (key, value) in fields {
            held.text(key);
            held.text(value);
        }
        self.fields.append(&held.finish())
    }

    pub fn copy(&mut self, raw: &Raw) -> Result<(), Failure> {
        self.enter(&raw.hash, raw.lines)?;
        self.count += 1;
        let (start, from) = (self.packer.written(), raw.frames.first().map_or(0, |frame| frame.bytes.start));
        for frame in &raw.frames {
            let moved = start + (frame.bytes.start - from)..start + (frame.bytes.end - from);
            self.index.append(&Frame { bytes: moved, ..frame.clone() }.encoded())?;
            self.frames += 1;
        }
        self.packer.write(&raw.packed)?;
        self.marks.append(&raw.marks)?;
        self.fields.append(&raw.fields)
    }

    fn enter(&mut self, hash: &ContentHash, lines: u32) -> Result<(), Failure> {
        let mut row = Writer::default();
        row.raw(hash.bytes());
        row.raw(&lines.to_le_bytes());
        row.raw(&self.frames.to_le_bytes());
        row.fixed(self.marks.written());
        row.fixed(self.fields.written());
        self.contents.append(&row.finish())
    }

    pub fn indexed(mut self) -> Result<Ordered, Failure> {
        self.enter(&ContentHash::from_bytes([0; 32]), 0)?;
        self.packer.section("contents")?;
        self.contents.pour(&mut self.packer, self.deadline)?;
        self.packer.section("frame-index")?;
        self.index.pour(&mut self.packer, self.deadline)?;
        self.packer.section("marks")?;
        self.marks.pour(&mut self.packer, self.deadline)?;
        self.packer.section("fields")?;
        self.fields.pour(&mut self.packer, self.deadline)?;
        let mut counts = Writer::default();
        counts.number(u64::from(self.count));
        counts.number(u64::from(self.frames));
        Ordered::begin(self.packer, HASHES, self.count, counts.finish())
    }
}

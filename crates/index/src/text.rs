use sift_core::fields::FieldValue;
use sift_core::hash::{ContentHash, checksum};
use sift_core::num::{at, thin, wide};
use sift_core::place;
use sift_core::text::{Converted, Kind};
use sift_core::time::Deadline;
use sift_core::wire::Writer;
use sift_store::container::{Grain, Packer};
use sift_store::failure::Failure;
use sift_store::files::Draft;
use sift_store::spool::Spool;

use crate::framed::Frame;
use crate::frames::{FRAME_TARGET, squeezed};
use crate::sorted::{HASHES, Ordered};
use crate::texts::{MARKED_CLEAR, MARKED_SET, Mark, Raw, TEXT_VERSION};

#[derive(Clone, Copy)]
struct TextPart<'a> {
    hash: &'a ContentHash,
    lines: u32,
    text: &'a str,
    marks: &'a [Mark],
    fields: &'a [u8],
}

pub struct TextWriter<'a> {
    packer: Packer,
    contents: Spool<'a>,
    index: Spool<'a>,
    marks: Spool<'a>,
    fields: Spool<'a>,
    deadline: Deadline,
    count: u32,
    frames: u32,
    open: Vec<u8>,
    first_line: u32,
    filled: bool,
}

impl<'a> TextWriter<'a> {
    pub fn begin(draft: Box<dyn Draft>, spools: [Spool<'a>; 4], deadline: Deadline) -> Result<Self, Failure> {
        let packer = Packer::begin(draft, "frames")?;
        let [contents, index, marks, fields] = spools;
        Ok(Self {
            packer,
            contents,
            index,
            marks,
            fields,
            deadline,
            count: 0,
            frames: 0,
            open: Vec::new(),
            first_line: 0,
            filled: false,
        })
    }

    #[must_use]
    pub const fn count(&self) -> u32 {
        self.count
    }

    pub fn add(&mut self, hash: &ContentHash, converted: &Converted, fields: &[FieldValue]) -> Result<(), Failure> {
        let lines = converted.lines();
        let text = converted.span(1, lines);
        let marks = marks_of(converted);
        let fields = encoded_fields(fields);
        self.write(TextPart { hash, lines, text, marks: &marks, fields: &fields })
    }

    pub fn copy(&mut self, raw: &Raw) -> Result<(), Failure> {
        self.write(TextPart {
            hash: &raw.hash,
            lines: raw.lines,
            text: &raw.text,
            marks: &raw.marks,
            fields: &raw.fields,
        })
    }

    fn write(&mut self, part: TextPart<'_>) -> Result<(), Failure> {
        let TextPart { hash, lines, text, marks, fields } = part;
        let mut start_frame = self.frames;
        let mut start_offset = thin(self.open.len());
        let held = text.split('\n').take(at(lines));
        for (number, line) in (1..).zip(held) {
            let offset = self.place(number, line)?;
            if number == 1 {
                start_frame = self.frames;
                start_offset = offset;
            }
        }
        self.enter(hash, lines, start_frame, start_offset)?;
        self.count = self.count.saturating_add(1);
        self.marks.append(&encoded_marks(marks))?;
        self.fields.append(fields)
    }

    fn place(&mut self, number: u32, line: &str) -> Result<u32, Failure> {
        let room = if self.filled { line.len().saturating_add(1) } else { line.len() };
        if self.filled && self.open.len().saturating_add(room) > FRAME_TARGET {
            self.flush()?;
        }
        let offset = if self.filled { self.open.len().saturating_add(1) } else { 0 };
        if self.filled {
            self.open.push(b'\n');
        } else {
            self.first_line = number;
        }
        self.open.extend_from_slice(line.as_bytes());
        self.filled = true;
        Ok(thin(offset))
    }

    fn flush(&mut self) -> Result<(), Failure> {
        if !self.filled {
            return Ok(());
        }
        let raw = self.open.len();
        let packed = squeezed(&self.open)?;
        let start = self.packer.written();
        let frame = Frame {
            bytes: start..start.saturating_add(wide(packed.len())),
            raw: wide(raw),
            checksum: checksum(&packed),
            first_line: self.first_line,
        };
        self.index.append(&frame.encoded())?;
        self.packer.write(&packed)?;
        self.open.clear();
        self.filled = false;
        self.frames = self.frames.saturating_add(1);
        Ok(())
    }

    fn enter(&mut self, hash: &ContentHash, lines: u32, frame: u32, offset: u32) -> Result<(), Failure> {
        let mut row = Writer::default();
        row.raw(hash.bytes());
        row.raw(&lines.to_le_bytes());
        row.raw(&frame.to_le_bytes());
        row.raw(&offset.to_le_bytes());
        row.long(self.marks.written());
        row.long(self.fields.written());
        self.contents.append(&row.finish())
    }

    pub fn indexed(mut self) -> Result<Ordered, Failure> {
        self.flush()?;
        self.enter(&ContentHash::from_bytes([0; 32]), 0, self.frames, 0)?;
        let looked_up =
            [("contents", self.contents), ("frame-index", self.index), ("marks", self.marks), ("fields", self.fields)];
        for (tag, spool) in looked_up {
            self.packer.section_in(tag, Grain::Fine)?;
            spool.pour(&mut self.packer, self.deadline)?;
        }
        let mut counts = Writer::default();
        counts.number(u64::from(self.count));
        counts.number(u64::from(self.frames));
        counts.byte(TEXT_VERSION);
        Ordered::begin(self.packer, HASHES, self.count, counts.finish())
    }
}

fn marks_of(converted: &Converted) -> Vec<Mark> {
    converted
        .blocks()
        .iter()
        .map(|block| Mark {
            block: block.clone(),
            title: if matches!(block.kind, Kind::Heading(_)) {
                converted.title(block).to_owned()
            } else {
                String::new()
            },
        })
        .collect()
}

fn encoded_marks(marks: &[Mark]) -> Vec<u8> {
    let mut encoded = Writer::default();
    for mark in marks {
        encoded.byte(mark.block.kind.tag());
        encoded.number(u64::from(mark.block.first_line));
        encoded.number(u64::from(mark.block.last_line));
        encoded.text(&mark.title);
        place::write(&mut encoded, mark.block.place.as_ref());
        encoded.byte(if mark.block.marked { MARKED_SET } else { MARKED_CLEAR });
    }
    encoded.finish()
}

fn encoded_fields(fields: &[FieldValue]) -> Vec<u8> {
    let mut held = Writer::default();
    for field in fields {
        held.text(&field.name);
        held.text(&field.value);
    }
    held.finish()
}

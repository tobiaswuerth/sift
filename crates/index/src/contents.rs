use std::ops::Range;

use sift_core::hash::ContentHash;
use sift_core::wire::Damaged;
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

pub(crate) const CONTENT: u64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Content {
    pub hash: ContentHash,
    pub lines: u32,
    pub frame: u32,
    pub offset: u32,
    pub last_frame: u32,
    pub marks: Range<u64>,
    pub fields: Range<u64>,
}

#[derive(Clone)]
struct ContentRow {
    hash: ContentHash,
    lines: u32,
    frame: u32,
    offset: u32,
    marks: u64,
    fields: u64,
}

pub(crate) struct ContentRows {
    own: ContentRow,
    next: ContentRow,
}

pub(crate) fn read_rows(container: &Container, io: Io<'_>, number: u32) -> Result<ContentRows, Failure> {
    let start = u64::from(number).saturating_mul(CONTENT);
    let bytes = container.read(io, "contents", start..start.saturating_add(CONTENT.saturating_mul(2)))?;
    let rows: Vec<ContentRow> = bytes.as_chunks::<60>().0.iter().map(content_row).collect();
    let (Some(own), Some(next)) = (rows.first(), rows.get(1)) else { return Err(container.damaged()) };
    Ok(ContentRows { own: own.clone(), next: next.clone() })
}

pub(crate) const fn content_of(rows: &ContentRows) -> Result<Content, Damaged> {
    let ContentRows { own, next } = rows;
    let ordered = own.marks <= next.marks
        && own.fields <= next.fields
        && (own.frame < next.frame || (own.frame == next.frame && own.offset <= next.offset));
    if !ordered {
        return Err(Damaged);
    }
    let shared = next.offset > 0 || next.frame == own.frame;
    let last_frame = if shared { next.frame } else { next.frame.saturating_sub(1) };
    let (marks, fields) = (own.marks..next.marks, own.fields..next.fields);
    Ok(Content { hash: own.hash, lines: own.lines, frame: own.frame, offset: own.offset, last_frame, marks, fields })
}

fn content_row(row: &[u8; 60]) -> ContentRow {
    ContentRow {
        hash: hash_of(row),
        lines: u32::from_le_bytes(word(row, 8)),
        frame: u32::from_le_bytes(word(row, 9)),
        offset: u32::from_le_bytes(word(row, 10)),
        marks: quad(word(row, 11), word(row, 12)),
        fields: quad(word(row, 13), word(row, 14)),
    }
}

fn hash_of(row: &[u8]) -> ContentHash {
    let hash = std::array::from_fn(|place| row.get(place).copied().unwrap_or_default());
    ContentHash::from_bytes(hash)
}

fn word(row: &[u8], place: usize) -> [u8; 4] {
    std::array::from_fn(|byte| row.get(place.saturating_mul(4).saturating_add(byte)).copied().unwrap_or_default())
}

pub(crate) const fn quad(low: [u8; 4], high: [u8; 4]) -> u64 {
    let ([one, two, three, four], [five, six, seven, eight]) = (low, high);
    u64::from_le_bytes([one, two, three, four, five, six, seven, eight])
}

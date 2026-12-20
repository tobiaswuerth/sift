use sift_core::hash::ContentHash;
use sift_core::wire::Damaged;
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;

use super::{CONTENT, Content, LEGACY_CONTENT, TextLayout, quad};

#[derive(Clone)]
struct ContentRow {
    hash: ContentHash,
    lines: u32,
    frames: u32,
    frame: u32,
    offset: u32,
    marks: u64,
    fields: u64,
}

pub(super) struct ContentRows {
    own: ContentRow,
    next: ContentRow,
}

pub(super) fn read_rows(
    container: &Container,
    layout: TextLayout,
    io: Io<'_>,
    number: u32,
) -> Result<ContentRows, Failure> {
    let width = match layout {
        TextLayout::Legacy => LEGACY_CONTENT,
        TextLayout::Spanning | TextLayout::Placed | TextLayout::Marked => CONTENT,
    };
    let start = u64::from(number).saturating_mul(width);
    let bytes = container.read(io, "contents", start..start.saturating_add(width.saturating_mul(2)))?;
    let rows: Vec<ContentRow> = match layout {
        TextLayout::Legacy => bytes.as_chunks::<56>().0.iter().map(legacy_row).collect(),
        TextLayout::Spanning | TextLayout::Placed | TextLayout::Marked => {
            bytes.as_chunks::<60>().0.iter().map(spanning_row).collect()
        }
    };
    let (Some(own), Some(next)) = (rows.first(), rows.get(1)) else { return Err(container.damaged()) };
    Ok(ContentRows { own: own.clone(), next: next.clone() })
}

pub(super) const fn content_of(layout: TextLayout, rows: &ContentRows) -> Result<Content, Damaged> {
    let ContentRows { own, next } = rows;
    let ordered = own.marks <= next.marks && own.fields <= next.fields;
    let ordered = match layout {
        TextLayout::Legacy => ordered && own.frames <= next.frames,
        TextLayout::Spanning | TextLayout::Placed | TextLayout::Marked => {
            ordered && (own.frame < next.frame || (own.frame == next.frame && own.offset <= next.offset))
        }
    };
    if !ordered {
        return Err(Damaged);
    }
    let (frames, frame, offset) = match layout {
        TextLayout::Legacy => (own.frames..next.frames, 0, 0),
        TextLayout::Spanning | TextLayout::Placed | TextLayout::Marked => (0..0, own.frame, own.offset),
    };
    let (marks, fields) = (own.marks..next.marks, own.fields..next.fields);
    Ok(Content { hash: own.hash, lines: own.lines, frames, frame, offset, marks, fields })
}

fn spanning_row(row: &[u8; 60]) -> ContentRow {
    ContentRow {
        hash: hash_of(row),
        lines: u32::from_le_bytes(word(row, 8)),
        frame: u32::from_le_bytes(word(row, 9)),
        offset: u32::from_le_bytes(word(row, 10)),
        marks: quad(word(row, 11), word(row, 12)),
        fields: quad(word(row, 13), word(row, 14)),
        frames: 0,
    }
}

fn legacy_row(row: &[u8; 56]) -> ContentRow {
    ContentRow {
        hash: hash_of(row),
        lines: u32::from_le_bytes(word(row, 8)),
        frames: u32::from_le_bytes(word(row, 9)),
        marks: quad(word(row, 10), word(row, 11)),
        fields: quad(word(row, 12), word(row, 13)),
        frame: 0,
        offset: 0,
    }
}

fn hash_of(row: &[u8]) -> ContentHash {
    let hash = std::array::from_fn(|place| row.get(place).copied().unwrap_or_default());
    ContentHash::from_bytes(hash)
}

fn word(row: &[u8], place: usize) -> [u8; 4] {
    std::array::from_fn(|byte| row.get(place.saturating_mul(4).saturating_add(byte)).copied().unwrap_or_default())
}

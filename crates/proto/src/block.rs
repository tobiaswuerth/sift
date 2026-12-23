use sift_core::num::wide;
use sift_core::place::{Place, read as read_place, write as write_place};
use sift_core::text::Kind;
use sift_core::wire::{Damaged, Reader, Writer};

pub const MOST_MESSAGE: u64 = 256 << 20;
pub const MOST_BLOCKS: u64 = 1 << 20;
pub const MOST_BLOCK_BYTES: u64 = 1 << 20;
const PIECE_FRAME: u64 = 64;

const MARK_CLEAR: u8 = 0;
const MARK_SET: u8 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: Kind,
    pub text: String,
    pub place: Option<Place>,
    pub marked: bool,
}

#[must_use]
pub fn fits(blocks: &[Piece]) -> bool {
    let within = |piece: &Piece| {
        wide(piece.text.len()) <= MOST_BLOCK_BYTES
            && piece.place.as_ref().is_none_or(|place| match place {
                Place::Sheet { name, .. } => wide(name.len()) <= MOST_BLOCK_BYTES,
                Place::Page(_) | Place::Slide(_) => true,
            })
    };
    wide(blocks.len()) <= MOST_BLOCKS && blocks.iter().all(within)
}

#[must_use]
pub(crate) fn weight(blocks: &[Piece]) -> u64 {
    let held = |piece: &Piece| {
        let named = match &piece.place {
            Some(Place::Sheet { name, .. }) => wide(name.len()),
            Some(Place::Page(_) | Place::Slide(_)) | None => 0,
        };
        PIECE_FRAME.saturating_add(wide(piece.text.len())).saturating_add(named)
    };
    blocks.iter().map(held).fold(0, u64::saturating_add)
}

pub fn write_blocks(writer: &mut Writer, blocks: &[Piece]) {
    writer.number(wide(blocks.len()));
    for piece in blocks {
        writer.byte(piece.kind.tag());
        writer.text(&piece.text);
        write_place(writer, piece.place.as_ref());
        writer.byte(if piece.marked { MARK_SET } else { MARK_CLEAR });
    }
}

pub fn read_blocks(reader: &mut Reader<'_>) -> Result<Vec<Piece>, Damaged> {
    read_listed(reader, MOST_BLOCKS, read_piece)
}

pub(crate) fn read_listed<'a, T>(
    reader: &mut Reader<'a>,
    most: u64,
    read: impl Fn(&mut Reader<'a>) -> Result<T, Damaged>,
) -> Result<Vec<T>, Damaged> {
    let count = reader.number()?;
    if count > most {
        return Err(Damaged);
    }
    (0..count).map(|_| read(reader)).collect()
}

fn read_piece(reader: &mut Reader<'_>) -> Result<Piece, Damaged> {
    let kind = Kind::of(reader.byte()?).ok_or(Damaged)?;
    let length = reader.number()?;
    if length > MOST_BLOCK_BYTES {
        return Err(Damaged);
    }
    let text = reader.raw(usize::try_from(length)?)?;
    let place = read_place(reader)?;
    if let Some(Place::Sheet { name, .. }) = &place
        && wide(name.len()) > MOST_BLOCK_BYTES
    {
        return Err(Damaged);
    }
    let marked = flag(reader)?;
    Ok(Piece { kind, text: std::str::from_utf8(text)?.to_owned(), place, marked })
}

fn flag(reader: &mut Reader<'_>) -> Result<bool, Damaged> {
    match reader.byte()? {
        MARK_CLEAR => Ok(false),
        MARK_SET => Ok(true),
        _ => Err(Damaged),
    }
}

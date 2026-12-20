use sift_core::num::wide;
use sift_core::place::{Place, read as read_place, write as write_place};
use sift_core::text::Kind;
use sift_core::wire::{Damaged, Reader, Writer};

pub const MOST_BLOCKS: u64 = 1 << 20;
pub const MOST_BLOCK_BYTES: u64 = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub kind: Kind,
    pub text: String,
    pub place: Option<Place>,
}

#[must_use]
pub fn fits(blocks: &[Piece]) -> bool {
    let within = |piece: &Piece| {
        wide(piece.text.len()) <= MOST_BLOCK_BYTES
            && piece.place.as_ref().is_none_or(|place| match place {
                Place::Sheet(name) => wide(name.len()) <= MOST_BLOCK_BYTES,
                Place::Page(_) | Place::Slide(_) => true,
            })
    };
    wide(blocks.len()) <= MOST_BLOCKS && blocks.iter().all(within)
}

pub fn write_blocks(writer: &mut Writer, blocks: &[Piece]) {
    writer.number(wide(blocks.len()));
    for piece in blocks {
        writer.byte(piece.kind.tag());
        writer.text(&piece.text);
        write_place(writer, piece.place.as_ref());
    }
}

pub fn read_blocks(reader: &mut Reader<'_>) -> Result<Vec<Piece>, Damaged> {
    let count = reader.number()?;
    if count > MOST_BLOCKS {
        return Err(Damaged);
    }
    let mut pieces = Vec::new();
    for _ in 0..count {
        pieces.push(read_piece(reader)?);
    }
    Ok(pieces)
}

fn read_piece(reader: &mut Reader<'_>) -> Result<Piece, Damaged> {
    let kind = Kind::of(reader.byte()?).ok_or(Damaged)?;
    let length = reader.number()?;
    if length > MOST_BLOCK_BYTES {
        return Err(Damaged);
    }
    let text = reader.raw(usize::try_from(length)?)?;
    let place = read_place(reader)?;
    if let Some(Place::Sheet(name)) = &place
        && wide(name.len()) > MOST_BLOCK_BYTES
    {
        return Err(Damaged);
    }
    Ok(Piece { kind, text: std::str::from_utf8(text)?.to_owned(), place })
}

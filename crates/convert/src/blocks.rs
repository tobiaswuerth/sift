use std::iter;

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::fault::ConvertFault;

pub(crate) const MOST_PIECES: usize = 1 << 18;
const PIECE_ROOM: usize = 512 << 10;
const LINE_ENDS: [char; 2] = ['\r', '\n'];
pub(crate) const TOO_MANY_PIECES: &str = "the file holds more blocks than the converter returns";
pub(crate) const MOST_TEXT: usize = 64 << 20;
pub(crate) const OVERSIZE: &str = "the converter produced blocks beyond the size limit: split the file";
pub(crate) const TOO_MUCH_TEXT: &str = "the file holds more text than the converter returns";

#[derive(Default)]
pub(crate) struct Blocks {
    pieces: Vec<Piece>,
    bytes: usize,
}

impl Blocks {
    pub(crate) fn push(&mut self, kind: Kind, text: &str, place: Place) -> Result<bool, ConvertFault> {
        self.take(kind, text, Some(place))
    }

    pub(crate) fn add(&mut self, kind: Kind, text: &str) -> Result<bool, ConvertFault> {
        self.take(kind, text, None)
    }

    fn take(&mut self, kind: Kind, text: &str, place: Option<Place>) -> Result<bool, ConvertFault> {
        let room = if kind == Kind::Table { usize::MAX } else { PIECE_ROOM };
        let before = self.pieces.len();
        for (part, on) in parted(text.trim(), room).zip(iter::repeat(place)) {
            self.bytes = grown(self.bytes, part.len())?;
            if self.pieces.len() >= MOST_PIECES {
                return Err(ConvertFault::Refused(TOO_MANY_PIECES.to_owned()));
            }
            self.pieces.push(Piece { kind, text: part.to_owned(), place: on, marked: false });
        }
        Ok(self.pieces.len() > before)
    }

    pub(crate) fn followed_by(mut self, later: Self) -> Result<Self, ConvertFault> {
        self.bytes = grown(self.bytes, later.bytes)?;
        self.pieces.extend(later.pieces);
        if self.pieces.len() > MOST_PIECES {
            return Err(ConvertFault::Refused(TOO_MANY_PIECES.to_owned()));
        }
        Ok(self)
    }

    pub(crate) fn finish(self) -> Vec<Piece> {
        self.pieces
    }
}

pub(crate) fn noted(text: &str) -> Piece {
    Piece { kind: Kind::Paragraph, text: text.to_owned(), place: None, marked: false }
}

pub(crate) fn grown(bytes: usize, more: usize) -> Result<usize, ConvertFault> {
    bytes.checked_add(more).filter(|bytes| *bytes <= MOST_TEXT).ok_or_else(too_much_text)
}

pub(crate) fn too_much_text() -> ConvertFault {
    ConvertFault::Refused(TOO_MUCH_TEXT.to_owned())
}

fn parted(text: &str, room: usize) -> impl Iterator<Item = &str> {
    let mut rest = text.trim_matches(LINE_ENDS).trim_end();
    let mut parts = Vec::new();
    while rest.len() > room {
        let (part, after) = rest.split_at_checked(lined(rest, room).len()).unwrap_or((rest, ""));
        parts.push(part.trim_end());
        rest = after;
    }
    parts.push(rest);
    parts.into_iter().filter(|part| !part.trim().is_empty())
}

pub(crate) fn fitting(text: &str) -> impl Iterator<Item = &str> {
    parted(text, PIECE_ROOM)
}

pub(crate) fn fitted(piece: Piece) -> Vec<Piece> {
    let parts: Vec<&str> = fitting(&piece.text).collect();
    if parts.len() < 2 {
        return vec![piece];
    }
    parts.into_iter().map(|part| Piece { text: part.to_owned(), place: piece.place.clone(), ..piece }).collect()
}

pub(crate) fn lined(text: &str, room: usize) -> &str {
    let head = text.get(..text.floor_char_boundary(room)).unwrap_or_default();
    let end = head.rfind('\n').or_else(|| head.rfind(' '));
    end.and_then(|end| head.get(..=end)).unwrap_or(head)
}

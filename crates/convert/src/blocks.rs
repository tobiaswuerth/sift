use sift_core::num::wide;
use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::{MOST_BLOCK_BYTES, Piece};

use crate::fault::ConvertFault;

pub(crate) const MOST_PIECES: usize = 1 << 18;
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
        let body = text.trim();
        if body.is_empty() {
            return Ok(false);
        }
        if wide(body.len()) > MOST_BLOCK_BYTES {
            return Err(ConvertFault::Refused(OVERSIZE.to_owned()));
        }
        let bytes = grown(self.bytes, body.len())?;
        if self.pieces.len() >= MOST_PIECES {
            return Err(ConvertFault::Refused(TOO_MANY_PIECES.to_owned()));
        }
        self.bytes = bytes;
        self.pieces.push(Piece { kind, text: body.to_owned(), place, marked: false });
        Ok(true)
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

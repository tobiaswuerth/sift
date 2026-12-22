use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::fault::ConvertFault;

pub(crate) const MOST_PIECES: usize = 1 << 18;
pub(crate) const TOO_MANY_PIECES: &str = "the file holds more blocks than the converter returns";
pub(crate) const MOST_TEXT: usize = 64 << 20;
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
        let long = || ConvertFault::Refused(TOO_MUCH_TEXT.to_owned());
        let bytes = self.bytes.checked_add(body.len()).filter(|bytes| *bytes <= MOST_TEXT).ok_or_else(long)?;
        if self.pieces.len() >= MOST_PIECES {
            return Err(ConvertFault::Refused(TOO_MANY_PIECES.to_owned()));
        }
        self.bytes = bytes;
        self.pieces.push(Piece { kind, text: body.to_owned(), place, marked: false });
        Ok(true)
    }

    pub(crate) fn finish(self) -> Vec<Piece> {
        self.pieces
    }
}

use sift_core::place::Place;
use sift_core::text::Kind;
use sift_proto::block::Piece;

use crate::fault::ConvertFault;

pub(crate) const MOST_PIECES: usize = 1 << 18;

pub(crate) fn push(pieces: &mut Vec<Piece>, kind: Kind, text: &str, place: Place) -> Result<(), ConvertFault> {
    if pieces.len() >= MOST_PIECES {
        return Err(crowded());
    }
    pieces.push(Piece { kind, text: text.to_owned(), place: Some(place), marked: false });
    Ok(())
}

pub(crate) fn append(pieces: &mut Vec<Piece>, more: Vec<Piece>) -> Result<(), ConvertFault> {
    let total = pieces.len().checked_add(more.len()).ok_or_else(crowded)?;
    if total > MOST_PIECES {
        return Err(crowded());
    }
    pieces.extend(more);
    Ok(())
}

pub(crate) fn crowded() -> ConvertFault {
    ConvertFault::Refused("the file holds more blocks than the converter returns".to_owned())
}

pub(crate) fn enabled(value: Option<&str>) -> bool {
    value.is_none_or(|text| !matches!(text.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"))
}

pub(crate) fn flagged(value: Option<&str>) -> bool {
    value.is_some_and(|text| matches!(text.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on"))
}

pub(crate) struct Skip {
    depth: usize,
}

impl Skip {
    pub(crate) const fn new() -> Self {
        Self { depth: 0 }
    }

    pub(crate) const fn active(&self) -> bool {
        self.depth > 0
    }

    pub(crate) fn open(&mut self) -> Result<bool, ConvertFault> {
        if !self.active() {
            return Ok(false);
        }
        self.depth = self.depth.checked_add(1).ok_or_else(crowded)?;
        Ok(true)
    }

    pub(crate) const fn begin(&mut self) {
        self.depth = 1;
    }

    pub(crate) const fn close(&mut self) -> bool {
        let Some(depth) = self.depth.checked_sub(1) else {
            return false;
        };
        self.depth = depth;
        true
    }
}

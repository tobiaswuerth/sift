use sift_model::reading_package::ReaderPieces;

use crate::session::decoding::ReaderFiles;
use crate::session::opening::{PreparedParts, ReaderRoute};

#[must_use]
pub fn processor_files(pieces: &ReaderPieces) -> ReaderFiles<'_> {
    ReaderFiles {
        decoder: &pieces.decoder,
        prompter: None,
        fold: &pieces.fold,
        seat: &pieces.seat,
        stack: &pieces.stack,
        blank: &pieces.blank,
        sight: &pieces.sight,
        route: ReaderRoute::Processor,
    }
}

#[must_use]
pub fn prepared_files<'a>(pieces: &'a ReaderPieces, parts: &'a PreparedParts) -> ReaderFiles<'a> {
    ReaderFiles { prompter: Some(&pieces.decoder), route: ReaderRoute::Prepared(parts), ..processor_files(pieces) }
}

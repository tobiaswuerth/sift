use sift_model::reading_package::ReaderPieces;

use crate::session::decoding::{ReaderFiles, ReaderRoute};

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

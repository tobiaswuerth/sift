use sift_core::hash::ContentHash;
use sift_index::collection::Collection;
use sift_store::failure::Failure;
use sift_store::readings::{PictureAsked, PictureReading, ReadingKey, ReadingStep};

use crate::picture_readings::{PictureSaid, refused};
use crate::unpublished_readings::UnpublishedReadings;

pub(super) struct ReadingNotes<'a> {
    pub(super) unpublished: &'a UnpublishedReadings,
    pub(super) readers: ContentHash,
}

impl ReadingNotes<'_> {
    pub(super) const fn asked(&self, picture: ContentHash) -> PictureAsked {
        PictureAsked { picture, readers: self.readers }
    }

    pub(super) const fn key(&self, picture: ContentHash, step: ReadingStep) -> ReadingKey {
        ReadingKey { asked: self.asked(picture), step }
    }

    pub(super) fn said(&self, collection: &Collection, picture: ContentHash) -> Result<PictureSaid, Failure> {
        self.unpublished.said(collection, &self.asked(picture))
    }

    pub(super) fn keep(&self, reading: PictureReading) {
        self.unpublished.keep(reading);
    }

    pub(super) fn refuse(&self, picture: ContentHash, reason: String) {
        self.keep(refused(self.key(picture, ReadingStep::Outline), reason));
    }
}

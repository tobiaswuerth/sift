use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::wire::Damaged;
use sift_index::collection::Collection;
use sift_store::failure::Failure;
use sift_store::pages::{readings_of, steps_of};
use sift_store::readings::{PictureAsked, PictureReading, ReadingKey, ReadingOutcome, ReadingStep};

use crate::picture_readings::{PictureSaid, WholeReading, whole_by_steps};

#[derive(Default)]
pub(crate) struct UnpublishedReadings {
    made: Mutex<BTreeMap<ReadingKey, PictureReading>>,
    lost: Mutex<BTreeSet<ContentHash>>,
    left: Mutex<BTreeSet<ContentHash>>,
}

const fn steps_from(asked: PictureAsked) -> std::ops::RangeInclusive<ReadingKey> {
    let (first, last) = (ReadingStep::Outline, ReadingStep::Picture(u32::MAX));
    ReadingKey { asked, step: first }..=ReadingKey { asked, step: last }
}

impl UnpublishedReadings {
    pub(crate) fn keep(&self, reading: PictureReading) {
        locked(&self.made).insert(reading.key, reading);
    }

    pub(crate) fn pictures(&self) -> BTreeSet<ContentHash> {
        locked(&self.made).keys().map(|key| key.asked.picture).collect()
    }

    pub(crate) fn of(&self, pictures: &BTreeSet<ContentHash>) -> Vec<PictureReading> {
        let made = locked(&self.made);
        made.values().filter(|reading| pictures.contains(&reading.key.asked.picture)).cloned().collect()
    }

    pub(crate) fn forget_in_store(&self, kept: &[ReadingKey]) {
        let mut made = locked(&self.made);
        for key in kept {
            made.remove(key);
        }
    }

    pub(crate) fn forget_without_document(&self, offered: &BTreeSet<ContentHash>, kept: &[ReadingKey]) {
        let (mut made, mut left) = (locked(&self.made), locked(&self.left));
        let listed: BTreeSet<ContentHash> = kept.iter().map(|key| key.asked.picture).collect();
        let unlisted = |picture: &ContentHash| offered.contains(picture) && !listed.contains(picture);
        let gone: BTreeSet<ContentHash> = left.extract_if(.., |picture| unlisted(picture)).collect();
        made.retain(|key, _| !gone.contains(&key.asked.picture));
    }

    pub(crate) fn leave(&self, pictures: BTreeSet<ContentHash>) {
        locked(&self.left).extend(pictures);
    }

    pub(crate) fn distrust(&self, pictures: &[ContentHash]) -> bool {
        let mut lost = locked(&self.lost);
        let known = lost.len();
        lost.extend(pictures);
        lost.len() > known
    }

    pub(crate) fn trust_again(&self, picture: &ContentHash) {
        locked(&self.lost).remove(picture);
    }

    pub(crate) fn whole(&self, collection: &Collection, asked: &PictureAsked) -> Result<Option<WholeReading>, Failure> {
        if locked(&self.lost).contains(&asked.picture) {
            return Ok(None);
        }
        let unpublished = |(key, reading): (&ReadingKey, &PictureReading)| (key.step, reading.outcome.clone());
        let fresh: Vec<_> = locked(&self.made).range(steps_from(*asked)).map(unpublished).collect();
        let stored = steps_of(collection.snapshot().pages(), collection.working(), asked)?;
        let mut steps: BTreeMap<ReadingStep, ReadingOutcome> =
            stored.into_iter().map(|read| (read.step, read.outcome)).collect();
        steps.extend(fresh);
        Ok(whole_by_steps(&steps))
    }

    pub(crate) fn said(&self, collection: &Collection, asked: &PictureAsked) -> Result<PictureSaid, Failure> {
        let unpublished = |(key, reading): (&ReadingKey, &PictureReading)| (*key, reading.clone());
        let fresh: Vec<_> = locked(&self.made).range(steps_from(*asked)).map(unpublished).collect();
        let stored = readings_of(collection.snapshot().pages(), collection.working(), asked)?;
        let mut readings: BTreeMap<ReadingKey, PictureReading> =
            stored.into_iter().map(|reading| (reading.key, reading)).collect();
        readings.extend(fresh);
        match PictureSaid::of(readings.values()) {
            Ok(said) => Ok(said),
            Err(Damaged) => Ok(PictureSaid::default()),
        }
    }
}

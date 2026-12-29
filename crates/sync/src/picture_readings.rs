use std::collections::{BTreeMap, BTreeSet};

use sift_core::num::{at, thin};
use sift_core::page::DecoderTask;
use sift_core::wire::{Damaged, Reader, Writer, flag};
use sift_encode::paging::{PageOutline, RegionTexts, RegionWritten};
use sift_index::frames::{sealed, unsealed};
use sift_proto::calls::{read_outline, write_outline};
use sift_proto::reading::PageText;
use sift_store::failure::Failure;
use sift_store::readings::{PictureAsked, PictureReading, ReadingKey, ReadingOutcome, ReadingStep};

const MOST_READING: u64 = 64 << 20;

#[derive(PartialEq, Eq)]
enum WrittenBy {
    Reader,
    Describer,
}

pub(crate) enum PageSaid {
    Text(PageText),
    Refused(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WholeReading {
    Text,
    Refused,
}

pub(crate) fn whole_by_steps(steps: &BTreeMap<ReadingStep, ReadingOutcome>) -> Option<WholeReading> {
    let (mut wanted, mut told) = (None, 0_u32);
    for (step, outcome) in steps {
        match (step, outcome) {
            (ReadingStep::Outline, ReadingOutcome::Refused { .. }) => return Some(WholeReading::Refused),
            (ReadingStep::Outline, ReadingOutcome::Outlined { owed }) => wanted = Some(*owed),
            (ReadingStep::Outline, ReadingOutcome::Read { .. }) => return None,
            (ReadingStep::Region(_) | ReadingStep::Picture(_), _) => told = told.saturating_add(1),
        }
    }
    wanted.filter(|owed| told >= *owed).map(|_| WholeReading::Text)
}

#[derive(Clone, Copy)]
pub(crate) struct RegionOwed {
    pub(crate) place: usize,
    pub(crate) task: DecoderTask,
}

#[derive(Default)]
pub(crate) struct PictureSaid {
    outline: Option<PageOutline>,
    refused: Option<String>,
    written: RegionTexts,
    passed: BTreeSet<usize>,
}

pub(crate) fn outlined(asked: PictureAsked, outline: &PageOutline) -> Result<PictureReading, Failure> {
    let mut writer = Writer::default();
    writer.byte(u8::from(outline.lined));
    write_outline(&mut writer, &outline.regions);
    let key = ReadingKey { asked, step: ReadingStep::Outline };
    let outcome = ReadingOutcome::Outlined { owed: thin(regions_owed(outline).count()) };
    Ok(PictureReading { key, outcome, packed: sealed(&writer.finish())? })
}

pub(crate) fn written(key: ReadingKey, text: &PageText) -> Result<PictureReading, Failure> {
    let outcome = ReadingOutcome::Read { end: text.end };
    Ok(PictureReading { key, outcome, packed: sealed(text.text.as_bytes())? })
}

pub(crate) const fn refused(key: ReadingKey, reason: String) -> PictureReading {
    PictureReading { key, outcome: ReadingOutcome::Refused { reason }, packed: Vec::new() }
}

fn text(packed: &[u8]) -> Result<String, Damaged> {
    String::from_utf8(unsealed(packed, MOST_READING)?).map_err(|_encoding| Damaged)
}

fn outline(packed: &[u8]) -> Result<PageOutline, Damaged> {
    let raw = unsealed(packed, MOST_READING)?;
    let mut reader = Reader::new(&raw);
    let lined = flag(&mut reader)?;
    Ok(PageOutline { lined, regions: read_outline(&mut reader)? })
}

pub(crate) fn regions_owed(outline: &PageOutline) -> impl Iterator<Item = RegionOwed> + '_ {
    let regions = outline.regions.iter().enumerate();
    regions.filter_map(|(place, region)| Some(RegionOwed { place, task: region.owed? }))
}

impl PictureSaid {
    pub(crate) fn of<'a>(readings: impl Iterator<Item = &'a PictureReading>) -> Result<Self, Damaged> {
        let mut said = Self::default();
        for reading in readings {
            match reading.key.step {
                ReadingStep::Outline => said.take_outline(reading)?,
                ReadingStep::Region(place) => said.enter(at(place), &WrittenBy::Reader, reading)?,
                ReadingStep::Picture(place) => said.enter(at(place), &WrittenBy::Describer, reading)?,
            }
        }
        Ok(said)
    }

    fn take_outline(&mut self, reading: &PictureReading) -> Result<(), Damaged> {
        match &reading.outcome {
            ReadingOutcome::Outlined { .. } => self.outline = Some(outline(&reading.packed)?),
            ReadingOutcome::Read { .. } => return Err(Damaged),
            ReadingOutcome::Refused { reason } => self.refused = Some(reason.clone()),
        }
        Ok(())
    }

    fn enter(&mut self, place: usize, by: &WrittenBy, reading: &PictureReading) -> Result<(), Damaged> {
        if let ReadingOutcome::Read { end } = reading.outcome {
            let text = PageText { text: text(&reading.packed)?, end };
            self.written.insert(place, RegionWritten { described: *by == WrittenBy::Describer, text });
        } else {
            self.passed.insert(place);
        }
        Ok(())
    }

    pub(crate) fn owed(&self) -> Option<Vec<RegionOwed>> {
        let told = |place: usize| self.written.contains_key(&place) || self.passed.contains(&place);
        Some(regions_owed(self.outline.as_ref()?).filter(|owed| !told(owed.place)).collect())
    }

    pub(crate) fn whole(&self) -> Option<PageSaid> {
        if let Some(reason) = &self.refused {
            return Some(PageSaid::Refused(reason.clone()));
        }
        let done = self.owed()?.is_empty();
        self.outline.as_ref().filter(|_| done).map(|outline| PageSaid::Text(outline.joined(&self.written)))
    }

    pub(crate) const fn outline(&self) -> Option<&PageOutline> {
        self.outline.as_ref()
    }
}

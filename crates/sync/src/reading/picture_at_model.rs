use std::collections::VecDeque;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_encode::paging::{PageModels, PageOutline, RegionTexts};
use sift_encode::{Bell, Submitted, WorkerFault};
use sift_proto::calls::{CropAsked, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::reading::PageText;
use sift_store::failure::Failure;
use sift_store::readings::{PictureReading, ReadingStep};

use super::reading_notes::ReadingNotes;
use super::witness::{WordsSeen, WrittenPage};
use crate::losses::WorkRuns;
use crate::picture_readings::{PictureSaid, RegionOwed, outlined, refused, regions_owed, written};

const PAGE_UNOUTLINED: &str = "the model answered no regions for the page: use the same sift on both ends";

enum StepAnswer {
    Outlined(Submitted<Vec<Vec<OutlinedRegion>>>),
    Written { owed: RegionOwed, text: Submitted<PageText> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LookedAtAs {
    Page,
    Witness,
    Control,
}

enum PageLayout {
    NotAnswered,
    Regions(Vec<OutlinedRegion>),
    Refused(String),
}

pub(super) struct PictureAtModel {
    pub(super) looked_at_as: LookedAtAs,
    pub(super) hash: ContentHash,
    pub(super) picture: Picture,
    pub(super) runs: WorkRuns,
    pub(super) written: WordsSeen,
    layout: PageLayout,
    owed: VecDeque<RegionOwed>,
    calls: Vec<StepAnswer>,
    lost: Option<WorkerFault>,
}

pub(super) struct ModelSide<'a> {
    pub(super) models: &'a PageModels,
    pub(super) notes: ReadingNotes<'a>,
    pub(super) bell: Bell,
}

pub(super) enum PictureProgress {
    Open,
    Done,
    Lost(WorkerFault),
}

impl PictureAtModel {
    pub(super) fn of(hash: ContentHash, picture: Picture, said: &PictureSaid) -> Self {
        let outline = said.outline().map(|outline| PageLayout::Regions(outline.regions.clone()));
        let owed = said.owed().unwrap_or_default().into();
        Self {
            looked_at_as: LookedAtAs::Page,
            hash,
            picture,
            runs: WorkRuns::default(),
            written: WordsSeen::Nothing,
            layout: outline.unwrap_or(PageLayout::NotAnswered),
            owed,
            calls: Vec::new(),
            lost: None,
        }
    }

    pub(super) fn proof(looked_at_as: LookedAtAs, page: WrittenPage) -> Self {
        Self { looked_at_as, ..Self::of(page.hash, page.picture, &PictureSaid::default()) }
    }

    pub(super) fn alone(&self) -> bool {
        self.looked_at_as != LookedAtAs::Page || self.runs.left() <= 1
    }

    pub(super) const fn refused(&self) -> Option<&String> {
        if let PageLayout::Refused(reason) = &self.layout { Some(reason) } else { None }
    }

    pub(super) const fn calls_out(&self) -> usize {
        self.calls.len()
    }

    pub(super) const fn lost(&self) -> bool {
        self.lost.is_some()
    }

    pub(super) fn after(self, fault: &WorkerFault) -> Self {
        Self { runs: self.runs.after(fault), ..self }
    }

    pub(super) fn take_progress(&mut self) -> PictureProgress {
        if !self.calls.is_empty() {
            return PictureProgress::Open;
        }
        match self.lost.take() {
            Some(fault) => PictureProgress::Lost(fault),
            None if matches!(self.layout, PageLayout::NotAnswered) || !self.owed.is_empty() => PictureProgress::Open,
            None => PictureProgress::Done,
        }
    }
}

impl ModelSide<'_> {
    fn step(&self, owed: RegionOwed) -> ReadingStep {
        let place = thin(owed.place);
        if self.models.describes(owed.task) { ReadingStep::Picture(place) } else { ReadingStep::Region(place) }
    }

    fn keep(&self, one: &PictureAtModel, reading: PictureReading) {
        if one.looked_at_as == LookedAtAs::Page {
            self.notes.keep(reading);
        }
    }

    pub(super) fn keep_blank(&self, picture: ContentHash) -> Result<(), Failure> {
        let empty = PageOutline { lined: self.models.lined, regions: Vec::new() };
        self.notes.keep(outlined(self.notes.asked(picture), &empty)?);
        Ok(())
    }

    pub(super) fn hand_out(&self, one: &mut PictureAtModel) {
        if matches!(one.layout, PageLayout::NotAnswered) {
            return self.ask_outline(one);
        }
        while let Some(owed) = one.owed.pop_front() {
            match self.asked(one, owed) {
                Ok(text) => {
                    text.ring(&self.bell);
                    one.calls.push(StepAnswer::Written { owed, text });
                }
                Err(WorkerFault::Refused(reason)) => {
                    self.keep(one, refused(self.notes.key(one.hash, self.step(owed)), reason));
                }
                Err(fault) => {
                    one.owed.push_front(owed);
                    one.lost = Some(fault).filter(|fault| !fault.is_put_off());
                    return;
                }
            }
        }
    }

    fn ask_outline(&self, one: &mut PictureAtModel) {
        if !one.calls.is_empty() {
            return;
        }
        if !self.models.outliner.standing().roomy {
            return;
        }
        match self.models.outliner.outline(vec![one.picture.clone()]) {
            Ok(answer) => {
                answer.ring(&self.bell);
                one.calls.push(StepAnswer::Outlined(answer));
            }
            Err(fault) => self.set_back(one, fault),
        }
    }

    fn asked(&self, one: &PictureAtModel, owed: RegionOwed) -> Result<Submitted<PageText>, WorkerFault> {
        let decoder = self.models.decoder(owed.task);
        if !decoder.standing().roomy {
            return Err(WorkerFault::Crowded);
        }
        let regions = if let PageLayout::Regions(regions) = &one.layout { regions.as_slice() } else { &[] };
        let region = regions.get(owed.place);
        let crop = region.and_then(|region| one.picture.cropped(&region.corners));
        let picture = crop.ok_or_else(|| WorkerFault::Refused(PAGE_UNOUTLINED.to_owned()))?;
        decoder.write(CropAsked { task: owed.task, picture })
    }

    fn set_back(&self, one: &mut PictureAtModel, fault: WorkerFault) {
        if let WorkerFault::Refused(reason) = fault {
            self.keep(one, refused(self.notes.key(one.hash, ReadingStep::Outline), reason.clone()));
            one.layout = PageLayout::Refused(reason);
        } else {
            one.lost = Some(fault).filter(|fault| !fault.is_put_off());
        }
    }

    pub(super) fn collect(&self, one: &mut PictureAtModel) -> Result<(), Failure> {
        for call in std::mem::take(&mut one.calls) {
            let arrived = match &call {
                StepAnswer::Outlined(answer) => answer.arrived(Duration::ZERO),
                StepAnswer::Written { text, .. } => text.arrived(Duration::ZERO),
            };
            if !arrived {
                one.calls.push(call);
                continue;
            }
            match call {
                StepAnswer::Outlined(answer) => self.outline(one, answer)?,
                StepAnswer::Written { owed, text } => self.write(one, owed, text)?,
            }
        }
        Ok(())
    }

    fn outline(&self, one: &mut PictureAtModel, answer: Submitted<Vec<Vec<OutlinedRegion>>>) -> Result<(), Failure> {
        let unoutlined = || WorkerFault::Refused(PAGE_UNOUTLINED.to_owned());
        let regions = match answer.finish().and_then(|pages| pages.into_iter().next().ok_or_else(unoutlined)) {
            Ok(regions) => regions,
            Err(fault) => {
                self.set_back(one, fault);
                return Ok(());
            }
        };
        let outline = self.models.outline(&one.picture, regions);
        one.written = WordsSeen::of(&outline.joined(&RegionTexts::new()));
        self.keep(one, outlined(self.notes.asked(one.hash), &outline)?);
        one.runs = WorkRuns::default();
        one.owed = regions_owed(&outline).collect();
        one.layout = PageLayout::Regions(outline.regions);
        Ok(())
    }

    fn write(&self, one: &mut PictureAtModel, owed: RegionOwed, answer: Submitted<PageText>) -> Result<(), Failure> {
        let step = self.step(owed);
        match answer.finish() {
            Ok(text) => {
                one.runs = WorkRuns::default();
                one.written = if text.lettered() { WordsSeen::Words } else { one.written };
                self.keep(one, written(self.notes.key(one.hash, step), &text)?);
            }
            Err(fault) if fault.is_put_off() => one.owed.push_back(owed),
            Err(WorkerFault::Refused(reason)) => self.keep(one, refused(self.notes.key(one.hash, step), reason)),
            Err(fault) => {
                one.owed.push_back(owed);
                one.lost.get_or_insert(fault);
            }
        }
        Ok(())
    }
}

use std::collections::BTreeMap;
use std::sync::Arc;

use sift_core::page::{DecoderTask, PageEnd};
use sift_core::page_described::described_text;
use sift_core::page_text::{RegionSaid, page_text};
use sift_proto::calls::OutlinedRegion;
use sift_proto::page::Picture;
use sift_proto::reading::PageText;

use crate::role::{Decoder, Outliner};

pub const MOST_PAGE_CROPS: usize = 1 << 12;
const REGION_BREAK: &str = "\n\n";

pub struct PageModels {
    pub outliner: Arc<dyn Outliner>,
    pub reader: Arc<dyn Decoder>,
    pub describer: Option<Arc<dyn Decoder>>,
    pub lined: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PageOutline {
    pub lined: bool,
    pub regions: Vec<OutlinedRegion>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionWritten {
    pub described: bool,
    pub text: PageText,
}

pub type RegionTexts = BTreeMap<usize, RegionWritten>;

const fn worse(one: PageEnd, other: PageEnd) -> PageEnd {
    match (one, other) {
        (PageEnd::InLoop, _) | (_, PageEnd::InLoop) => PageEnd::InLoop,
        (PageEnd::AtBound, _) | (_, PageEnd::AtBound) => PageEnd::AtBound,
        (PageEnd::Whole, PageEnd::Whole) => PageEnd::Whole,
    }
}

impl PageModels {
    #[must_use]
    pub fn describes(&self, task: DecoderTask) -> bool {
        task == DecoderTask::Picture && self.describer.is_some()
    }

    #[must_use]
    pub fn decoder(&self, task: DecoderTask) -> &dyn Decoder {
        let describing = self.describer.as_deref().filter(|_| task == DecoderTask::Picture);
        describing.unwrap_or_else(|| self.reader.as_ref())
    }

    #[must_use]
    pub fn outline(&self, picture: &Picture, regions: Vec<OutlinedRegion>) -> PageOutline {
        let mut left = MOST_PAGE_CROPS;
        let owing = |region: OutlinedRegion| {
            let owed = region.owed.filter(|_| left > 0 && picture.cropped(&region.corners).is_some());
            left = left.saturating_sub(usize::from(owed.is_some()));
            OutlinedRegion { owed, ..region }
        };
        PageOutline { lined: self.lined, regions: regions.into_iter().map(owing).collect() }
    }
}

impl PageOutline {
    #[must_use]
    pub fn joined(&self, written: &RegionTexts) -> PageText {
        let end = written.values().map(|region| region.text.end).fold(PageEnd::Whole, worse);
        let shown: BTreeMap<usize, String> =
            written.iter().map(|(place, region)| (*place, self.shown(region))).collect();
        let said = |place: usize| shown.get(&place).map(String::as_str).filter(|text| !text.trim().is_empty());
        let text = if self.lined {
            let regions = self.regions.iter().enumerate().map(|(place, region)| RegionSaid {
                label: &region.label,
                corners: region.corners,
                text: said(place).unwrap_or(&region.text),
            });
            page_text(&regions.collect::<Vec<RegionSaid<'_>>>()).text
        } else {
            (0..self.regions.len()).filter_map(said).flat_map(|piece| [piece, REGION_BREAK]).collect()
        };
        PageText { text, end }
    }

    fn shown(&self, region: &RegionWritten) -> String {
        let RegionWritten { described, text } = region;
        if *described && !self.lined { described_text(&text.text) } else { text.text.clone() }
    }
}

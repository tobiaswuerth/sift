use crate::hands::{by_hands, hands_for};
use crate::lines::detected::{DetectorMaps, TextLine, closer_plan, text_lines};
use crate::lines::grey::GreyPage;
use crate::lines::region_texts::{RegionText, region_texts};
use crate::lines::sheet::{DetectorSheet, SheetPlan};
use crate::lines::strips::{LineStrip, line_strips};
use crate::page_regions::PageRegion;
use crate::patches::Raster;
use crate::session::Breakdown;
use crate::session::lining::SpotsFound;

const LINE_HANDS: &str = "sift-model-lines";
const LEAST_LINES_A_HAND: usize = 16;

pub struct LinesSheet {
    grey: GreyPage,
    pub(crate) sheet: DetectorSheet,
}

pub struct LinesCut {
    pub(crate) lines: Vec<TextLine>,
    pub(crate) strips: Vec<LineStrip>,
}

pub struct LinesRead {
    pub(crate) lines: Vec<TextLine>,
    pub(crate) texts: Vec<String>,
}

pub enum LinesLook {
    Closer(LinesSheet),
    Cut(LinesCut),
}

fn cut_strips(page: &GreyPage, lines: &[TextLine], hands: usize) -> Result<Vec<LineStrip>, Breakdown> {
    let cut = |first: usize, group: &[TextLine]| -> Vec<LineStrip> {
        let placed = |strip: LineStrip| LineStrip { line: strip.line.saturating_add(first), ..strip };
        line_strips(page, group).into_iter().map(placed).collect()
    };
    by_hands(LINE_HANDS, lines, hands_for(lines.len(), LEAST_LINES_A_HAND, hands), cut)
}

impl LinesRead {
    #[must_use]
    pub fn placed(&self, regions: &[PageRegion]) -> Vec<RegionText> {
        region_texts(regions, &self.lines, &self.texts)
    }
}

impl LinesSheet {
    pub fn of(page: &Raster<'_>, hands: usize) -> Result<Self, Breakdown> {
        let grey = GreyPage::of(page);
        let sheet = DetectorSheet::laid(&grey, SheetPlan::usual(&grey), hands)?;
        Ok(Self { grey, sheet })
    }

    pub fn seen(self, spots: &SpotsFound, hands: usize) -> Result<LinesLook, Breakdown> {
        let Self { grey, sheet } = self;
        let maps = DetectorMaps { seg: &spots.seg, dist: &spots.dist };
        if let Some(plan) = closer_plan(&grey, &sheet, &maps) {
            let closer = DetectorSheet::laid(&grey, plan, hands)?;
            return Ok(LinesLook::Closer(Self { grey, sheet: closer }));
        }
        let lines = text_lines(&grey, &sheet, &maps);
        let strips = cut_strips(&grey, &lines, hands)?;
        Ok(LinesLook::Cut(LinesCut { lines, strips }))
    }
}

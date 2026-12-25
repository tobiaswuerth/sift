use std::collections::BTreeMap;
use std::path::Path;

use sift_core::num::at;
use sift_model::lines_package::{LinesPackage, LinesPieces, LinesReference};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;

use crate::hands::by_hands;
use crate::lines::detected::{DetectorMaps, TextLine, closer_plan, text_lines};
use crate::lines::grey::GreyPage;
use crate::lines::letters::{LineAlphabet, LineFrames, LineRead, surest};
use crate::lines::region_texts::{RegionText, region_texts};
use crate::lines::sheet::{DetectorSheet, SheetPlan};
use crate::lines::strips::{LineStrip, STRIP_HEIGHT, line_strips, strips_ink};
use crate::page_regions::PageRegion;
use crate::patches::Raster;
use crate::session::decoding::ReaderRoute;
use crate::session::lining::{Lining, PictureFed, SpotsFound};
use crate::session::rungs::{context_of, engine_rung};
use crate::session::staffing::threads;
use crate::session::{Breakdown, Runtime};

pub(crate) const DETECTOR_PART: &str = "detector";
pub(crate) const RECOGNISER_PART: &str = "recogniser";
pub(crate) const LINE_RUNG: Rung = Rung { rows: 64, tokens: 8192 };
const MOST_STRIPS: usize = 64;
const MOST_BATCH_WIDTH: usize = 8192;
const FRAME_STEP: usize = 4;
const LINE_HANDS: &str = "sift-model-lines";
const LEAST_LINES_A_HAND: usize = 16;

pub struct LinesReader {
    lining: Lining,
    alphabet: LineAlphabet,
    classes: usize,
    hands: usize,
}

struct ReadLines {
    lines: Vec<TextLine>,
    texts: Vec<String>,
}

fn batched(widths: &[usize]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..widths.len()).collect();
    let width = |place: usize| widths.get(place).copied().unwrap_or(0);
    order.sort_by_key(|place| width(*place));
    let mut batches: Vec<Vec<usize>> = Vec::new();
    for place in order {
        let fits = |batch: &&mut Vec<usize>| {
            let rows = batch.len().saturating_add(1);
            rows <= MOST_STRIPS && rows.saturating_mul(width(place)) <= MOST_BATCH_WIDTH
        };
        match batches.last_mut().filter(fits) {
            Some(batch) => batch.push(place),
            None => batches.push(vec![place]),
        }
    }
    batches
}

#[must_use]
pub fn line_hands(lines: usize, hands: usize) -> usize {
    hands.min(lines.div_ceil(LEAST_LINES_A_HAND)).max(1)
}

fn cut_strips(page: &GreyPage, lines: &[TextLine], hands: usize) -> Result<Vec<LineStrip>, Breakdown> {
    let cut = |first: usize, group: &[TextLine]| -> Vec<LineStrip> {
        let placed = |strip: LineStrip| LineStrip { line: strip.line.saturating_add(first), ..strip };
        line_strips(page, group).into_iter().map(placed).collect()
    };
    by_hands(LINE_HANDS, lines, line_hands(lines.len(), hands), cut)
}

fn reading_with(runtime: &Runtime, lining: Lining, package: &LinesPackage) -> LinesReader {
    let alphabet = LineAlphabet::new(package.letters().to_vec());
    LinesReader { lining, alphabet, classes: at(package.recipe().classes), hands: threads(runtime) }
}

impl LinesReader {
    pub fn of(runtime: &Runtime, package: &LinesPackage) -> Result<Self, Breakdown> {
        let recipe = package.recipe();
        if at(recipe.strip) != STRIP_HEIGHT {
            let what =
                format!("the recogniser reads lines {} pixels high, where sift cuts {STRIP_HEIGHT}", recipe.strip);
            return Err(Breakdown::Shape(what));
        }
        let lining = Lining::open(runtime, &package.pieces(), ReaderRoute::Processor)?;
        Ok(reading_with(runtime, lining, package))
    }

    pub fn on_engines(runtime: &Runtime, package: &LinesPackage, rung: &Path) -> Result<Self, Breakdown> {
        let held = engine_rung(runtime, rung)?;
        if held != LINE_RUNG {
            let what = format!(
                "says {} lines of {} pixels, where a line model's engines take {} of {}",
                held.rows, held.tokens, LINE_RUNG.rows, LINE_RUNG.tokens
            );
            return Err(Breakdown::Unrecorded(Unfit::Record(what)));
        }
        let pieces =
            LinesPieces { detector: context_of(rung, DETECTOR_PART), recogniser: context_of(rung, RECOGNISER_PART) };
        Ok(reading_with(runtime, Lining::open(runtime, &pieces, ReaderRoute::Engine)?, package))
    }

    fn spots(&mut self, sheet: &DetectorSheet) -> Result<SpotsFound, Breakdown> {
        let size = sheet.plan.size;
        self.lining.spots(&PictureFed { height: size.height, width: size.width, ink: &sheet.ink })
    }

    fn found(&mut self, page: &GreyPage) -> Result<Vec<TextLine>, Breakdown> {
        let mut sheet = DetectorSheet::laid(page, SheetPlan::usual(page));
        let mut spots = self.spots(&sheet)?;
        if let Some(plan) = closer_plan(page, &sheet, &DetectorMaps { seg: &spots.seg, dist: &spots.dist }) {
            sheet = DetectorSheet::laid(page, plan);
            spots = self.spots(&sheet)?;
        }
        Ok(text_lines(page, &sheet, &DetectorMaps { seg: &spots.seg, dist: &spots.dist }))
    }

    fn batch(&mut self, strips: &[LineStrip]) -> Result<Vec<LineRead>, Breakdown> {
        let widest = strips.iter().map(|strip| strip.width).max().unwrap_or(0).next_multiple_of(FRAME_STEP);
        let own: Vec<i64> = strips.iter().map(|strip| i64::try_from(strip.width).unwrap_or(i64::MAX)).collect();
        let fed = PictureFed { height: STRIP_HEIGHT, width: widest, ink: &strips_ink(strips, widest) };
        let read = self.lining.frames(&fed, &own, self.classes)?;
        let each = read.frames.max(1);
        let rows = read.classes.chunks(each).zip(read.sure.chunks(each)).zip(strips);
        let line = |((classes, sure), strip): ((&[i64], &[f32]), &LineStrip)| {
            self.alphabet.read(strip.width, &LineFrames { classes, sure })
        };
        Ok(rows.map(line).collect())
    }

    fn letters(&mut self, strips: &[LineStrip]) -> Result<Vec<LineRead>, Breakdown> {
        let widths: Vec<usize> = strips.iter().map(|strip| strip.width).collect();
        let mut reads: BTreeMap<usize, LineRead> = BTreeMap::new();
        for places in batched(&widths) {
            let held: Vec<LineStrip> = places.iter().filter_map(|place| strips.get(*place).cloned()).collect();
            reads.extend(places.into_iter().zip(self.batch(&held)?));
        }
        Ok(reads.into_values().collect())
    }

    fn lines(&mut self, page: &Raster<'_>) -> Result<ReadLines, Breakdown> {
        let grey = GreyPage::of(page);
        let lines = self.found(&grey)?;
        let strips = cut_strips(&grey, &lines, self.hands)?;
        let reads = self.letters(&strips)?;
        Ok(ReadLines { texts: surest(lines.len(), &strips, reads), lines })
    }

    pub fn texts(&mut self, page: &Raster<'_>, regions: &[PageRegion]) -> Result<Vec<RegionText>, Breakdown> {
        let read = self.lines(page)?;
        Ok(region_texts(regions, &read.lines, &read.texts))
    }

    pub fn reread(&mut self) -> Result<LinesReference, Breakdown> {
        let page = LinesReference::page();
        let read = self.lines(&Raster { height: page.height, width: page.width, pixels: &page.pixels })?;
        Ok(LinesReference { lines: read.texts.into_iter().filter(|text| !text.is_empty()).collect() })
    }

    pub fn checked(mut self, package: &LinesPackage) -> Result<Self, Breakdown> {
        let (seen, reference) = (self.reread()?, package.reference());
        let what = if seen.lines.is_empty() {
            String::from("holds no line, since the networks read nothing of the one that sift draws")
        } else if seen == *reference {
            return Ok(self);
        } else {
            format!("states {} for the drawn line, where its networks read {}", reference.text(), seen.text())
        };
        Err(Breakdown::Unrecorded(Unfit::part(&package.recipe().files.reference, what)))
    }
}

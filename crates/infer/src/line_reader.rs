use std::collections::BTreeMap;
use std::path::Path;

use sift_core::num::at;
use sift_model::lines_package::{LinesPackage, LinesPieces, LinesReference};
use sift_model::rung::Rung;
use sift_model::unfit::Unfit;

use crate::lines::letters::{LineAlphabet, LineFrames, LineRead, surest};
use crate::lines::looks::{LinesCut, LinesLook, LinesRead, LinesSheet};
use crate::lines::strips::{LineStrip, STRIP_HEIGHT, strips_ink};
use crate::patches::Raster;
use crate::session::decoding::ReaderRoute;
use crate::session::lining::{LineNetworks, Lining, PictureFed, SpotsFound};
use crate::session::rungs::{context_of, engine_rung};
use crate::session::staffing::threads;
use crate::session::{Breakdown, Runtime};

pub(crate) const DETECTOR_PART: &str = "detector";
pub(crate) const RECOGNISER_PART: &str = "recogniser";
const RUN_STRIPS: u32 = 16;
pub(crate) const LINE_RUNG: Rung = Rung { rows: RUN_STRIPS, tokens: 8192 };
const MOST_BATCH_WIDTH: usize = 8192;
const FRAME_STEP: usize = 4;

pub struct LinesReader {
    networks: Box<dyn LineNetworks>,
    alphabet: LineAlphabet,
    classes: usize,
    hands: usize,
}

#[must_use]
pub fn line_runs(widths: &[usize]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..widths.len()).collect();
    let width = |place: usize| widths.get(place).copied().unwrap_or(0);
    order.sort_by_key(|place| width(*place));
    let mut runs: Vec<Vec<usize>> = Vec::new();
    for place in order {
        let fits = |run: &&mut Vec<usize>| {
            let rows = run.len().saturating_add(1);
            rows <= at(RUN_STRIPS) && rows.saturating_mul(width(place)) <= MOST_BATCH_WIDTH
        };
        match runs.last_mut().filter(fits) {
            Some(run) => run.push(place),
            None => runs.push(vec![place]),
        }
    }
    runs
}

impl LinesReader {
    #[must_use]
    pub fn over(networks: Box<dyn LineNetworks>, package: &LinesPackage, hands: usize) -> Self {
        let alphabet = LineAlphabet::new(package.letters().to_vec());
        Self { networks, alphabet, classes: at(package.recipe().classes), hands }
    }

    pub fn of(runtime: &Runtime, package: &LinesPackage) -> Result<Self, Breakdown> {
        let recipe = package.recipe();
        if at(recipe.strip) != STRIP_HEIGHT {
            let what =
                format!("the recogniser reads lines {} pixels high, where sift cuts {STRIP_HEIGHT}", recipe.strip);
            return Err(Breakdown::Shape(what));
        }
        let lining = Lining::open(runtime, &package.pieces(), ReaderRoute::Processor)?;
        Ok(Self::over(Box::new(lining), package, threads(runtime)))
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
        let opened = Lining::open(runtime, &pieces, ReaderRoute::Engine);
        opened.map(|lining| Self::over(Box::new(lining), package, threads(runtime)))
    }

    pub fn spots(&mut self, laid: &LinesSheet) -> Result<SpotsFound, Breakdown> {
        let (size, ink) = (laid.sheet.plan.size, &laid.sheet.ink);
        self.networks.spots(&PictureFed { height: size.height, width: size.width, ink })
    }

    fn batch(&mut self, strips: &[LineStrip]) -> Result<Vec<LineRead>, Breakdown> {
        let widest = strips.iter().map(|strip| strip.width).max().unwrap_or(0).next_multiple_of(FRAME_STEP);
        let own: Vec<i64> = strips.iter().map(|strip| i64::try_from(strip.width).unwrap_or(i64::MAX)).collect();
        let fed = PictureFed { height: STRIP_HEIGHT, width: widest, ink: &strips_ink(strips, widest) };
        let read = self.networks.frames(&fed, &own, self.classes)?;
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
        for places in line_runs(&widths) {
            let held: Vec<LineStrip> = places.iter().filter_map(|place| strips.get(*place).cloned()).collect();
            reads.extend(places.into_iter().zip(self.batch(&held)?));
        }
        Ok(reads.into_values().collect())
    }

    pub fn read(&mut self, cut: LinesCut) -> Result<LinesRead, Breakdown> {
        let LinesCut { lines, strips } = cut;
        let reads = self.letters(&strips)?;
        Ok(LinesRead { texts: surest(lines.len(), &strips, reads), lines })
    }

    pub fn page(&mut self, page: &Raster<'_>) -> Result<LinesRead, Breakdown> {
        let mut laid = LinesSheet::of(page, self.hands)?;
        loop {
            let spots = self.spots(&laid)?;
            match laid.seen(&spots, self.hands)? {
                LinesLook::Closer(closer) => laid = closer,
                LinesLook::Cut(cut) => return self.read(cut),
            }
        }
    }

    pub fn reread(&mut self) -> Result<LinesReference, Breakdown> {
        let page = LinesReference::page();
        let read = self.page(&Raster { height: page.height, width: page.width, pixels: &page.pixels })?;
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

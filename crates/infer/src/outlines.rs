use std::path::Path;

use sift_model::layout_package::{LayoutCandidate, LayoutPackage, LayoutReference};
use sift_model::package::Device;
use sift_model::published_layout::BOX_NUMBERS;
use sift_model::unfit::Unfit;

use crate::page_regions::{PageAnswer, PageFrame, PageRegion, USUAL_LEAST_SURE, page_regions};
use crate::patches::Raster;
use crate::session::opening::ReaderRoute;
use crate::session::outlining::{LAYOUT_PART, Outlines, Outlining, PagesGiven};
use crate::session::rungs::{context_of, engine_rung};
use crate::session::{Breakdown, Runtime};
use crate::stretching::stretched;

const REFERENCE_FOUND: usize = 8;
const CENTRE_NUMBERS: usize = 2;

pub struct PageSquare {
    height: usize,
    width: usize,
    pixels: Vec<f32>,
}

impl PageSquare {
    pub fn of(page: &Raster<'_>, side: usize, hands: usize) -> Result<Self, Breakdown> {
        let pixels = stretched(page, side, hands)?.pixels;
        Ok(Self { height: page.height, width: page.width, pixels })
    }
}

pub struct PageOutliner {
    outlining: Outlining,
    side: u32,
    kinds: usize,
}

fn extent(corners: &[f32], first: usize) -> f64 {
    let along = corners.iter().skip(first).step_by(CENTRE_NUMBERS).copied();
    f64::from(along.clone().fold(f32::MIN, f32::max) - along.fold(f32::MAX, f32::min))
}

fn candidate(logits: &[f32], numbers: &[f32]) -> LayoutCandidate {
    let (mut kind, mut most) = (0_u32, f32::MIN);
    for (place, logit) in (0_u32..).zip(logits) {
        if *logit > most {
            most = *logit;
            kind = place;
        }
    }
    let number = |place: usize| numbers.get(place).copied().map_or(0.0, f64::from);
    let corners = numbers.get(CENTRE_NUMBERS..).unwrap_or(&[]);
    let bounds = [number(0), number(1), extent(corners, 0), extent(corners, 1)];
    LayoutCandidate { kind, sure: 1.0 / (1.0 + f64::from(-most).exp()), bounds }
}

#[must_use]
pub fn candidates(outlines: &Outlines, kinds: usize) -> Vec<LayoutCandidate> {
    let rows = outlines.logits.chunks(kinds.max(1)).zip(outlines.boxes.chunks(BOX_NUMBERS));
    rows.map(|(logits, numbers)| candidate(logits, numbers)).collect()
}

impl PageOutliner {
    pub(crate) const fn around(outlining: Outlining, package: &LayoutPackage) -> Self {
        let recipe = package.recipe();
        Self { outlining, side: recipe.side, kinds: recipe.labels.len() }
    }

    pub fn of(runtime: &Runtime, package: &LayoutPackage, device: Device) -> Result<Self, Breakdown> {
        let outlining = Outlining::open(runtime, &package.files(device).graph, ReaderRoute::Processor)?;
        Ok(Self::around(outlining, package))
    }

    pub fn on_engine(runtime: &Runtime, package: &LayoutPackage, rung: &Path) -> Result<Self, Breakdown> {
        let (held, side) = (engine_rung(runtime, rung)?, package.recipe().side);
        if held.tokens != side {
            let what = format!("says pages of {} pixels a side, where this model's have {side}", held.tokens);
            return Err(Breakdown::Unrecorded(Unfit::Record(what)));
        }
        let outlining = Outlining::open(runtime, &context_of(rung, LAYOUT_PART), ReaderRoute::Engine);
        outlining.map(|outlining| Self::around(outlining, package))
    }

    #[must_use]
    pub fn side(&self) -> usize {
        usize::try_from(self.side).unwrap_or(usize::MAX)
    }

    pub fn outline(&mut self, pixels: &[f32]) -> Result<Outlines, Breakdown> {
        self.outlining.outline(&PagesGiven { side: self.side(), pixels })
    }

    pub fn regions(&mut self, page: &PageSquare) -> Result<Vec<PageRegion>, Breakdown> {
        let Outlines { logits, boxes, relative, successor, .. } = self.outline(&page.pixels)?;
        let frame =
            PageFrame { kinds: self.kinds, height: page.height, width: page.width, least_sure: USUAL_LEAST_SURE };
        let answer = PageAnswer { logits: &logits, boxes: &boxes, relative: &relative, successor: &successor };
        Ok(page_regions(&answer, &frame))
    }

    fn seen(&mut self) -> Result<Vec<LayoutCandidate>, Breakdown> {
        let pixels: Vec<f32> = LayoutReference::pixels(self.side).into_iter().map(f32::from).collect();
        Ok(candidates(&self.outline(&pixels)?, self.kinds))
    }

    pub fn reread(&mut self) -> Result<LayoutReference, Breakdown> {
        let mut found = self.seen()?;
        found.sort_by(|one, other| other.sure.total_cmp(&one.sure));
        found.truncate(REFERENCE_FOUND);
        Ok(LayoutReference { found })
    }

    pub fn checked(mut self, reference: &LayoutReference) -> Result<Self, Breakdown> {
        let seen = self.seen()?;
        reference.unlike(&seen).map_or(Ok(self), |place| Err(Breakdown::Mislaid { place }))
    }
}

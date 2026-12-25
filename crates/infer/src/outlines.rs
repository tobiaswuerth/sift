use std::path::Path;

use sift_model::layout_package::{LayoutCandidate, LayoutPackage, LayoutReference};
use sift_model::package::Device;
use sift_model::published_layout::BOX_NUMBERS;
use sift_model::unfit::Unfit;

use crate::hands::by_hands;
use crate::page_regions::{PageAnswer, PageFrame, PageRegion, USUAL_LEAST_SURE, page_regions};
use crate::patches::Raster;
use crate::session::decoding::ReaderRoute;
use crate::session::outlining::{LAYOUT_PAGES, LAYOUT_PART, Outlines, Outlining, PagesGiven};
use crate::session::rungs::{context_of, engine_rung};
use crate::session::staffing::threads;
use crate::session::{Breakdown, Runtime};
use crate::stretching::stretched;

const PAGE_HANDS: &str = "sift-model-pages";
const REFERENCE_FOUND: usize = 8;
const CENTRE_NUMBERS: usize = 2;

pub struct PageOutliner {
    outlining: Outlining,
    side: u32,
    kinds: usize,
    queries: usize,
    pages: usize,
    hands: usize,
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
    fn around(outlining: Outlining, package: &LayoutPackage, pages: u32, hands: usize) -> Self {
        let recipe = package.recipe();
        let far = |size: u32| usize::try_from(size).unwrap_or(usize::MAX);
        let (queries, pages) = (far(recipe.queries), far(pages));
        Self { outlining, side: recipe.side, kinds: recipe.labels.len(), queries, pages, hands }
    }

    pub fn of(runtime: &Runtime, package: &LayoutPackage, device: Device) -> Result<Self, Breakdown> {
        let outlining = Outlining::open(runtime, &package.files(device).graph, ReaderRoute::Processor)?;
        Ok(Self::around(outlining, package, LAYOUT_PAGES, threads(runtime)))
    }

    pub fn on_engine(runtime: &Runtime, package: &LayoutPackage, rung: &Path) -> Result<Self, Breakdown> {
        let (held, side) = (engine_rung(runtime, rung)?, package.recipe().side);
        if held.tokens != side {
            let what = format!("says pages of {} pixels a side, where this model's have {side}", held.tokens);
            return Err(Breakdown::Unrecorded(Unfit::Record(what)));
        }
        let outlining = Outlining::open(runtime, &context_of(rung, LAYOUT_PART), ReaderRoute::Engine);
        outlining.map(|outlining| Self::around(outlining, package, held.rows, threads(runtime)))
    }

    pub fn outline(&mut self, pixels: &[f32]) -> Result<Outlines, Breakdown> {
        let side = usize::try_from(self.side).unwrap_or(usize::MAX);
        self.outlining.outline(&PagesGiven { side, pixels })
    }

    pub fn regions(&mut self, pages: &[Raster<'_>]) -> Result<Vec<Vec<PageRegion>>, Breakdown> {
        let mut found = Vec::with_capacity(pages.len());
        for batch in pages.chunks(self.pages.max(1)) {
            found.extend(self.batch_regions(batch)?);
        }
        Ok(found)
    }

    fn batch_regions(&mut self, pages: &[Raster<'_>]) -> Result<Vec<Vec<PageRegion>>, Breakdown> {
        let side = usize::try_from(self.side).unwrap_or(usize::MAX);
        let all = |_: usize, group: &[Raster<'_>]| -> Vec<Vec<f32>> {
            group.iter().map(|page| stretched(page, side).pixels).collect()
        };
        let pixels = by_hands(PAGE_HANDS, pages, self.hands, all)?.concat();
        let outlines = self.outline(&pixels)?;
        let (rows, square) = (self.queries.max(1), self.queries.saturating_mul(self.queries).max(1));
        let scored = outlines.logits.chunks(rows.saturating_mul(self.kinds.max(1)));
        let placed = outlines.boxes.chunks(rows.saturating_mul(BOX_NUMBERS));
        let orders = outlines.relative.chunks(square).zip(outlines.successor.chunks(square));
        let answers = scored.zip(placed).zip(orders).zip(pages);
        let found = answers.map(|(((logits, boxes), (relative, successor)), page)| {
            let frame =
                PageFrame { kinds: self.kinds, height: page.height, width: page.width, least_sure: USUAL_LEAST_SURE };
            page_regions(&PageAnswer { logits, boxes, relative, successor }, &frame)
        });
        Ok(found.collect())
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

use std::collections::VecDeque;

use sift_core::page::PageTask;
use sift_proto::page::Picture;

use crate::outlines::PageOutliner;
use crate::page_regions::PageRegion;
use crate::patches::{RASTER_COLOURS, Raster};
use crate::prompting::ReadingAsk;
use crate::reading::{PagePlaces, PageStep};
use crate::regions::{RegionAsked, RegionReader};
use crate::session::Breakdown;

const PICTURE_KINDS: [&str; 4] = ["image", "header_image", "footer_image", "seal"];
const FORMULA_KINDS: [&str; 2] = ["display_formula", "inline_formula"];
const LEAST_REGION_SIDE: usize = 4;
const REGION_BREAK: &str = "\n\n";

struct RegionCut {
    ask: ReadingAsk,
    height: usize,
    width: usize,
    pixels: Vec<u8>,
}

struct ScanAtPlace {
    picture: Picture,
    waiting: Option<VecDeque<RegionCut>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanSizes {
    pub places: usize,
    pub rows: usize,
    pub region_words: usize,
}

pub struct ScanReader {
    outliner: PageOutliner,
    reader: RegionReader,
    labels: Vec<String>,
    rows: usize,
    places: Vec<Option<ScanAtPlace>>,
}

fn far(side: u32) -> usize {
    usize::try_from(side).unwrap_or(usize::MAX)
}

fn raster(picture: &Picture) -> Raster<'_> {
    Raster { height: far(picture.height()), width: far(picture.width()), pixels: picture.pixels() }
}

fn ask_for(label: &str) -> Option<ReadingAsk> {
    if PICTURE_KINDS.contains(&label) {
        return None;
    }
    let ask = match label {
        "table" => ReadingAsk::Table,
        "chart" => ReadingAsk::Chart,
        formula if FORMULA_KINDS.contains(&formula) => ReadingAsk::Formula,
        _ => ReadingAsk::Text,
    };
    Some(ask)
}

fn edge(corners: &[f32], first: usize, most: usize) -> [usize; 2] {
    let along = corners.iter().skip(first).step_by(2).copied();
    let low = along.clone().fold(f32::MAX, f32::min).max(0.0).floor();
    let high = along.fold(f32::MIN, f32::max).max(0.0).ceil();
    let whole = |value: f32| usize::try_from(crate::fitting::whole(f64::from(value))).unwrap_or(0).min(most);
    [whole(low), whole(high)]
}

fn cut(page: &Raster<'_>, region: &PageRegion, ask: ReadingAsk) -> Option<RegionCut> {
    let [left, right] = edge(&region.corners, 0, page.width);
    let [top, bottom] = edge(&region.corners, 1, page.height);
    let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
    if width < LEAST_REGION_SIDE || height < LEAST_REGION_SIDE {
        return None;
    }
    let stride = page.width.saturating_mul(RASTER_COLOURS);
    let lines = page.pixels.chunks(stride.max(1)).skip(top).take(height);
    let span = left.saturating_mul(RASTER_COLOURS)..right.saturating_mul(RASTER_COLOURS);
    let pixels = lines.flat_map(|line| line.get(span.clone()).unwrap_or(&[])).copied().collect();
    Some(RegionCut { ask, height, width, pixels })
}

impl ScanReader {
    #[must_use]
    pub fn new(outliner: PageOutliner, reader: RegionReader, labels: Vec<String>, sizes: ScanSizes) -> Self {
        let places = (0..sizes.places).map(|_| None).collect();
        Self { outliner, reader: reader.bounded(sizes.region_words), labels, rows: sizes.rows.max(1), places }
    }

    fn cuts(&self, page: &Raster<'_>, regions: &[PageRegion]) -> VecDeque<RegionCut> {
        let asked = |region: &PageRegion| {
            let label = self.labels.get(region.kind).map_or("", String::as_str);
            ask_for(label).and_then(|ask| cut(page, region, ask))
        };
        regions.iter().filter_map(asked).collect()
    }

    fn outline_new(&mut self, at_work: &[usize]) -> Result<(), Breakdown> {
        let unseen = |place: &usize| {
            let held = self.places.get(*place).and_then(Option::as_ref);
            held.filter(|scan| scan.waiting.is_none()).map(|_| *place)
        };
        let fresh: Vec<usize> = at_work.iter().filter_map(unseen).collect();
        let pages: Vec<Raster<'_>> = fresh
            .iter()
            .filter_map(|place| self.places.get(*place)?.as_ref())
            .map(|scan| raster(&scan.picture))
            .collect();
        let found = self.outliner.regions(&pages)?;
        let cuts: Vec<VecDeque<RegionCut>> =
            pages.iter().zip(&found).map(|(page, regions)| self.cuts(page, regions)).collect();
        for (place, waiting) in fresh.into_iter().zip(cuts) {
            let Some(Some(scan)) = self.places.get_mut(place) else { continue };
            scan.waiting = Some(waiting);
        }
        Ok(())
    }
}

impl PagePlaces for ScanReader {
    fn fill(&mut self, place: usize, _task: PageTask, picture: &Picture) -> Result<(), Breakdown> {
        let Some(held) = self.places.get_mut(place) else { return Err(Breakdown::Empty) };
        *held = Some(ScanAtPlace { picture: picture.clone(), waiting: None });
        Ok(())
    }

    fn step(&mut self, at_work: &[usize]) -> Result<Vec<PageStep>, Breakdown> {
        self.outline_new(at_work)?;
        let mut taken: Vec<RegionCut> = Vec::new();
        let mut shares = Vec::with_capacity(at_work.len());
        for place in at_work {
            let waiting = self.places.get_mut(*place).and_then(Option::as_mut).and_then(|scan| scan.waiting.as_mut());
            let left = waiting.as_ref().map_or(0, |held| held.len());
            let room = self.rows.saturating_sub(taken.len()).min(left);
            taken.extend(waiting.into_iter().flat_map(|held| held.drain(..room)));
            shares.push((left > 0).then_some(room));
        }
        let asked: Vec<RegionAsked<'_>> = taken
            .iter()
            .map(|cut| RegionAsked {
                raster: Raster { height: cut.height, width: cut.width, pixels: &cut.pixels },
                ask: cut.ask,
            })
            .collect();
        let mut texts = self.reader.read(&asked)?.into_iter();
        let mut piece = |count: usize| {
            let read: Vec<String> = texts.by_ref().take(count).collect();
            PageStep::Piece(read.iter().flat_map(|text| [text.as_str(), REGION_BREAK]).collect())
        };
        let stepped = shares.into_iter().map(|share| share.map_or(PageStep::End, &mut piece));
        Ok(stepped.collect())
    }

    fn free(&mut self, place: usize) {
        let Some(held) = self.places.get_mut(place) else { return };
        *held = None;
    }

    fn taken_a_turn(&self) -> usize {
        self.places.len()
    }
}

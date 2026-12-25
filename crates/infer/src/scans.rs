use std::collections::VecDeque;

use sift_core::page::{PageEnd, PageTask};
use sift_proto::page::Picture;

use crate::line_reader::LinesReader;
use crate::lined_page::{LinedRegion, lined_regions, lined_text};
use crate::outlines::PageOutliner;
use crate::page_regions::PageRegion;
use crate::patches::{RASTER_COLOURS, Raster};
use crate::prompting::ReadingAsk;
use crate::reading::{PagePlaces, PageStep};
use crate::regions::{ReadingSeats, RegionAsked, RegionRead, RegionReader};
use crate::session::Breakdown;

const PICTURE_KINDS: [&str; 4] = ["image", "header_image", "footer_image", "seal"];
const FORMULA_KINDS: [&str; 2] = ["display_formula", "inline_formula"];
const PAGE_NUMBER: &str = "number";
const LEAST_REGION_SIDE: usize = 4;
const REGION_BREAK: &str = "\n\n";

struct RegionCut {
    ask: ReadingAsk,
    height: usize,
    width: usize,
    pixels: Vec<u8>,
}

struct RegionWaiting {
    place: usize,
    index: usize,
    cut: RegionCut,
}

struct ScanOutlined {
    lined: Vec<LinedRegion>,
    texts: Vec<Option<String>>,
    cuts: VecDeque<RegionCut>,
}

struct SeatedRegion {
    ticket: usize,
    place: usize,
    index: usize,
}

struct ScanAtPlace {
    picture: Picture,
    lined: Vec<LinedRegion>,
    texts: Option<Vec<Option<String>>>,
    given: usize,
    end: PageEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanSizes {
    pub places: usize,
    pub rows: usize,
    pub region_words: usize,
}

pub struct ScanReader {
    outliner: PageOutliner,
    lines: Option<LinesReader>,
    reader: RegionReader,
    labels: Vec<String>,
    rows: usize,
    places: Vec<Option<ScanAtPlace>>,
    pool: VecDeque<RegionWaiting>,
    seats: Option<ReadingSeats>,
    seated: Vec<SeatedRegion>,
}

fn far(side: u32) -> usize {
    usize::try_from(side).unwrap_or(usize::MAX)
}

fn raster(picture: &Picture) -> Raster<'_> {
    Raster { height: far(picture.height()), width: far(picture.width()), pixels: picture.pixels() }
}

fn ask_for(label: &str) -> Option<ReadingAsk> {
    if PICTURE_KINDS.contains(&label) || label == PAGE_NUMBER {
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

fn cut(page: &Raster<'_>, region: &PageRegion, ask: ReadingAsk, reader: &RegionReader) -> Option<RegionCut> {
    let [left, right] = edge(&region.corners, 0, page.width);
    let [top, bottom] = edge(&region.corners, 1, page.height);
    let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
    if width < LEAST_REGION_SIDE || height < LEAST_REGION_SIDE || !reader.takes(height, width) {
        return None;
    }
    let stride = page.width.saturating_mul(RASTER_COLOURS);
    let lines = page.pixels.chunks(stride.max(1)).skip(top).take(height);
    let span = left.saturating_mul(RASTER_COLOURS)..right.saturating_mul(RASTER_COLOURS);
    let pixels = lines.flat_map(|line| line.get(span.clone()).unwrap_or(&[])).copied().collect();
    Some(RegionCut { ask, height, width, pixels })
}

struct RegionAsking<'a> {
    labels: &'a [String],
    reader: &'a RegionReader,
}

fn by_the_reader(page: &Raster<'_>, regions: &[PageRegion], asking: &RegionAsking<'_>) -> ScanOutlined {
    let RegionAsking { labels, reader } = *asking;
    let asked = |region: &PageRegion| ask_for(region.label(labels)).and_then(|ask| cut(page, region, ask, reader));
    let cuts: VecDeque<RegionCut> = regions.iter().filter_map(asked).collect();
    ScanOutlined { lined: Vec::new(), texts: vec![None; cuts.len()], cuts }
}

fn beside_lines(page: &Raster<'_>, lined: Vec<LinedRegion>, asking: &RegionAsking<'_>) -> ScanOutlined {
    let RegionAsking { labels, reader } = *asking;
    let (mut texts, mut cuts) = (Vec::with_capacity(lined.len()), VecDeque::new());
    for LinedRegion { region, text } in &lined {
        let ask = ask_for(region.label(labels)).filter(|ask| *ask != ReadingAsk::Text);
        let cut = ask.and_then(|ask| cut(page, region, ask, reader));
        texts.push(cut.is_none().then(|| text.clone()));
        cuts.extend(cut);
    }
    ScanOutlined { lined, texts, cuts }
}

impl ScanReader {
    #[must_use]
    pub fn new(outliner: PageOutliner, reader: RegionReader, labels: Vec<String>, sizes: ScanSizes) -> Self {
        let places = (0..sizes.places).map(|_| None).collect();
        let (reader, rows) = (reader.bounded(sizes.region_words), sizes.rows.max(1));
        let (pool, seated) = (VecDeque::new(), Vec::new());
        Self { outliner, lines: None, reader, labels, rows, places, pool, seats: None, seated }
    }

    #[must_use]
    pub fn lined(mut self, lines: LinesReader) -> Self {
        self.lines = Some(lines);
        self
    }

    fn outline_new(&mut self, at_work: &[usize]) -> Result<(), Breakdown> {
        let unseen = |place: &usize| {
            let held = self.places.get(*place).and_then(Option::as_ref);
            held.filter(|scan| scan.texts.is_none()).map(|_| *place)
        };
        let fresh: Vec<usize> = at_work.iter().filter_map(unseen).collect();
        let pages: Vec<Raster<'_>> = fresh
            .iter()
            .filter_map(|place| self.places.get(*place)?.as_ref())
            .map(|scan| raster(&scan.picture))
            .collect();
        let found = self.outliner.regions(&pages)?;
        let mut outlined = Vec::with_capacity(pages.len());
        let asking = RegionAsking { labels: &self.labels, reader: &self.reader };
        for (page, regions) in pages.iter().zip(found) {
            outlined.push(match self.lines.as_mut() {
                Some(lines) => beside_lines(page, lined_regions(lines, page, regions, &self.labels)?, &asking),
                None => by_the_reader(page, &regions, &asking),
            });
        }
        for (place, ScanOutlined { lined, texts, cuts }) in fresh.into_iter().zip(outlined) {
            let Some(Some(scan)) = self.places.get_mut(place) else { continue };
            let open = texts.iter().enumerate().filter(|(_, text)| text.is_none());
            let waiting = open.zip(cuts).map(|((index, _), cut)| RegionWaiting { place, index, cut });
            self.pool.extend(waiting);
            (scan.lined, scan.texts) = (lined, Some(texts));
        }
        Ok(())
    }

    fn read_on(&mut self) -> Result<(), Breakdown> {
        if self.pool.is_empty() && self.seated.is_empty() {
            return Ok(());
        }
        let mut seats = match self.seats.take() {
            Some(held) => held,
            None => ReadingSeats::of(&mut self.reader, self.rows)?,
        };
        let fresh: Vec<RegionWaiting> = self.pool.drain(..seats.free().min(self.pool.len())).collect();
        let first = seats.fed();
        let tickets = fresh.iter().enumerate().map(|(offset, waiting)| SeatedRegion {
            ticket: first.saturating_add(offset),
            place: waiting.place,
            index: waiting.index,
        });
        self.seated.extend(tickets);
        let asked: Vec<RegionAsked<'_>> = fresh
            .iter()
            .map(|waiting| RegionAsked {
                raster: Raster { height: waiting.cut.height, width: waiting.cut.width, pixels: &waiting.cut.pixels },
                ask: waiting.cut.ask,
            })
            .collect();
        for done in seats.turn(&mut self.reader, &asked)? {
            self.keep(&done)?;
        }
        self.seats = Some(seats);
        Ok(())
    }

    fn keep(&mut self, done: &RegionRead) -> Result<(), Breakdown> {
        let Some(at) = self.seated.iter().position(|seated| seated.ticket == done.ticket) else { return Ok(()) };
        let SeatedRegion { place, index, .. } = self.seated.swap_remove(at);
        let text = self.reader.worded(&done.words)?;
        let Some(scan) = self.places.get_mut(place).and_then(Option::as_mut) else { return Ok(()) };
        if !done.whole {
            scan.end = PageEnd::AtBound;
        }
        let Some(held) = scan.texts.as_mut().and_then(|texts| texts.get_mut(index)) else { return Ok(()) };
        *held = Some(text);
        Ok(())
    }

    fn give(&mut self, place: usize) -> PageStep {
        let Some(Some(scan)) = self.places.get_mut(place) else { return PageStep::End(PageEnd::Whole) };
        let Some(texts) = scan.texts.as_mut() else { return PageStep::End(PageEnd::Whole) };
        if scan.given == texts.len() {
            return PageStep::End(scan.end);
        }
        if !scan.lined.is_empty() {
            if texts.iter().any(Option::is_none) {
                return PageStep::Piece(String::new());
            }
            for (held, text) in scan.lined.iter_mut().zip(texts.iter_mut()) {
                held.text = text.take().unwrap_or_default();
            }
            scan.given = texts.len();
            return PageStep::Piece(lined_text(&scan.lined, &self.labels));
        }
        let mut piece = String::new();
        while let Some(text) = texts.get_mut(scan.given).and_then(Option::take) {
            piece.push_str(&text);
            piece.push_str(REGION_BREAK);
            scan.given = scan.given.saturating_add(1);
        }
        PageStep::Piece(piece)
    }
}

impl PagePlaces for ScanReader {
    fn fill(&mut self, place: usize, _task: PageTask, picture: &Picture) -> Result<(), Breakdown> {
        let Some(held) = self.places.get_mut(place) else { return Err(Breakdown::Empty) };
        let end = PageEnd::Whole;
        *held = Some(ScanAtPlace { picture: picture.clone(), lined: Vec::new(), texts: None, given: 0, end });
        Ok(())
    }

    fn step(&mut self, at_work: &[usize]) -> Result<Vec<PageStep>, Breakdown> {
        self.outline_new(at_work)?;
        self.read_on()?;
        Ok(at_work.iter().map(|place| self.give(*place)).collect())
    }

    fn free(&mut self, place: usize) {
        let Some(held) = self.places.get_mut(place) else { return };
        *held = None;
        self.pool.retain(|waiting| waiting.place != place);
        self.seated.retain(|seated| seated.place != place);
    }

    fn taken_a_turn(&self) -> usize {
        self.places.len()
    }
}

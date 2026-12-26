use std::collections::VecDeque;

use sift_core::looping::unlooped;
use sift_core::page::{PageEnd, PageTask};
use sift_proto::page::Picture;

use crate::line_reader::LinesReader;
use crate::lined_page::{LinedRegion, lined_regions, lined_text};
use crate::lines::described::described_text;
use crate::outlines::PageOutliner;
use crate::page_regions::PageRegion;
use crate::patches::{RASTER_COLOURS, Raster};
use crate::prompting::ReadingAsk;
use crate::reading::{PagePlaces, PageStep};
use crate::regions::{ReadingSeats, RegionAsked, RegionReader};
use crate::session::Breakdown;

const PICTURE_KINDS: [&str; 4] = ["image", "header_image", "footer_image", "seal"];
const FORMULA_KINDS: [&str; 2] = ["display_formula", "inline_formula"];
const PAGE_NUMBER: &str = "number";
const LEAST_REGION_SIDE: usize = 4;
const REGION_BREAK: &str = "\n\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RegionTask {
    Read(ReadingAsk),
    Describe,
}

struct RegionCut {
    task: RegionTask,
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

struct RegionKept {
    place: usize,
    index: usize,
    text: String,
    whole: bool,
    pictured: bool,
}

struct RegionDesk {
    reader: RegionReader,
    rows: usize,
    pool: VecDeque<RegionWaiting>,
    seats: Option<ReadingSeats>,
    seated: Vec<SeatedRegion>,
}

struct RegionDesks {
    reader: RegionDesk,
    describer: Option<RegionDesk>,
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
    desks: RegionDesks,
    labels: Vec<String>,
    places: Vec<Option<ScanAtPlace>>,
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

struct RegionAsking<'a> {
    labels: &'a [String],
    reader: &'a RegionReader,
    describer: Option<&'a RegionReader>,
}

impl RegionAsking<'_> {
    fn task(&self, label: &str) -> Option<RegionTask> {
        let described = self.describer.filter(|_| PICTURE_KINDS.contains(&label)).map(|_| RegionTask::Describe);
        described.or_else(|| ask_for(label).map(RegionTask::Read))
    }

    fn takes(&self, task: RegionTask, height: usize, width: usize) -> bool {
        let reader = match task {
            RegionTask::Read(_) => Some(self.reader),
            RegionTask::Describe => self.describer,
        };
        reader.is_some_and(|reader| reader.takes(height, width))
    }
}

fn edge(corners: &[f32], first: usize, most: usize) -> [usize; 2] {
    let along = corners.iter().skip(first).step_by(2).copied();
    let low = along.clone().fold(f32::MAX, f32::min).max(0.0).floor();
    let high = along.fold(f32::MIN, f32::max).max(0.0).ceil();
    let whole = |value: f32| usize::try_from(crate::fitting::whole(f64::from(value))).unwrap_or(0).min(most);
    [whole(low), whole(high)]
}

fn cut(page: &Raster<'_>, region: &PageRegion, task: RegionTask, asking: &RegionAsking<'_>) -> Option<RegionCut> {
    let [left, right] = edge(&region.corners, 0, page.width);
    let [top, bottom] = edge(&region.corners, 1, page.height);
    let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
    if width < LEAST_REGION_SIDE || height < LEAST_REGION_SIDE || !asking.takes(task, height, width) {
        return None;
    }
    let stride = page.width.saturating_mul(RASTER_COLOURS);
    let lines = page.pixels.chunks(stride.max(1)).skip(top).take(height);
    let span = left.saturating_mul(RASTER_COLOURS)..right.saturating_mul(RASTER_COLOURS);
    let pixels = lines.flat_map(|line| line.get(span.clone()).unwrap_or(&[])).copied().collect();
    Some(RegionCut { task, height, width, pixels })
}

fn by_the_reader(page: &Raster<'_>, regions: &[PageRegion], asking: &RegionAsking<'_>) -> ScanOutlined {
    let asked =
        |region: &PageRegion| asking.task(region.label(asking.labels)).and_then(|task| cut(page, region, task, asking));
    let cuts: VecDeque<RegionCut> = regions.iter().filter_map(asked).collect();
    ScanOutlined { lined: Vec::new(), texts: vec![None; cuts.len()], cuts }
}

fn beside_lines(page: &Raster<'_>, lined: Vec<LinedRegion>, asking: &RegionAsking<'_>) -> ScanOutlined {
    let (mut texts, mut cuts) = (Vec::with_capacity(lined.len()), VecDeque::new());
    for LinedRegion { region, text } in &lined {
        let task = asking.task(region.label(asking.labels)).filter(|task| *task != RegionTask::Read(ReadingAsk::Text));
        let cut = task.and_then(|task| cut(page, region, task, asking));
        texts.push(cut.is_none().then(|| text.clone()));
        cuts.extend(cut);
    }
    ScanOutlined { lined, texts, cuts }
}

fn asked(waiting: &RegionWaiting) -> RegionAsked<'_> {
    let ask = match waiting.cut.task {
        RegionTask::Read(ask) => ask,
        RegionTask::Describe => ReadingAsk::Text,
    };
    let RegionCut { height, width, ref pixels, .. } = waiting.cut;
    RegionAsked { raster: Raster { height, width, pixels }, ask }
}

impl RegionDesk {
    const fn new(reader: RegionReader, rows: usize) -> Self {
        Self { reader, rows, pool: VecDeque::new(), seats: None, seated: Vec::new() }
    }

    fn read_on(&mut self) -> Result<Vec<RegionKept>, Breakdown> {
        if self.pool.is_empty() && self.seated.is_empty() {
            return Ok(Vec::new());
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
        let asked: Vec<RegionAsked<'_>> = fresh.iter().map(asked).collect();
        let mut kept = Vec::new();
        for done in seats.turn(&mut self.reader, &asked)? {
            let Some(at) = self.seated.iter().position(|seated| seated.ticket == done.ticket) else { continue };
            let SeatedRegion { place, index, .. } = self.seated.swap_remove(at);
            let text = self.reader.worded(&done.words)?;
            kept.push(RegionKept { place, index, text, whole: done.whole, pictured: false });
        }
        self.seats = Some(seats);
        Ok(kept)
    }

    fn free(&mut self, place: usize) {
        self.pool.retain(|waiting| waiting.place != place);
        self.seated.retain(|seated| seated.place != place);
    }
}

impl RegionDesks {
    fn hold(&mut self, waiting: RegionWaiting) {
        let described = self.describer.as_mut().filter(|_| waiting.cut.task == RegionTask::Describe);
        described.unwrap_or(&mut self.reader).pool.push_back(waiting);
    }

    fn read_on(&mut self) -> Result<Vec<RegionKept>, Breakdown> {
        let mut kept = self.reader.read_on()?;
        if let Some(describer) = self.describer.as_mut() {
            kept.extend(describer.read_on()?.into_iter().map(|told| RegionKept { pictured: true, ..told }));
        }
        Ok(kept)
    }

    fn free(&mut self, place: usize) {
        self.reader.free(place);
        if let Some(describer) = self.describer.as_mut() {
            describer.free(place);
        }
    }
}

impl ScanReader {
    #[must_use]
    pub fn new(outliner: PageOutliner, reader: RegionReader, labels: Vec<String>, sizes: ScanSizes) -> Self {
        let places = (0..sizes.places).map(|_| None).collect();
        let reader = RegionDesk::new(reader.bounded(sizes.region_words), sizes.rows.max(1));
        Self { outliner, lines: None, desks: RegionDesks { reader, describer: None }, labels, places }
    }

    #[must_use]
    pub fn lined(mut self, lines: LinesReader) -> Self {
        self.lines = Some(lines);
        self
    }

    #[must_use]
    pub fn described(mut self, describer: RegionReader, rows: usize) -> Self {
        self.desks.describer = Some(RegionDesk::new(describer, rows.max(1)));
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
        let describing = self.desks.describer.as_ref().map(|desk| &desk.reader);
        let asking = RegionAsking { labels: &self.labels, reader: &self.desks.reader.reader, describer: describing };
        for (page, regions) in pages.iter().zip(found) {
            outlined.push(match self.lines.as_mut() {
                Some(lines) => beside_lines(page, lined_regions(lines, page, regions, &self.labels)?, &asking),
                None => by_the_reader(page, &regions, &asking),
            });
        }
        let mut waiting = Vec::new();
        for (place, ScanOutlined { lined, texts, cuts }) in fresh.into_iter().zip(outlined) {
            let Some(Some(scan)) = self.places.get_mut(place) else { continue };
            let open = texts.iter().enumerate().filter(|(_, text)| text.is_none());
            waiting.extend(open.zip(cuts).map(|((index, _), cut)| RegionWaiting { place, index, cut }));
            (scan.lined, scan.texts) = (lined, Some(texts));
        }
        for region in waiting {
            self.desks.hold(region);
        }
        Ok(())
    }

    fn read_on(&mut self) -> Result<(), Breakdown> {
        for RegionKept { place, index, text, whole, pictured } in self.desks.read_on()? {
            let Some(scan) = self.places.get_mut(place).and_then(Option::as_mut) else { continue };
            let once = unlooped(&text).map(str::to_owned);
            if once.is_some() {
                scan.end = PageEnd::InLoop;
            } else if !whole && scan.end == PageEnd::Whole {
                scan.end = PageEnd::AtBound;
            }
            let text = once.unwrap_or(text);
            let ruled = pictured && scan.lined.is_empty();
            let Some(held) = scan.texts.as_mut().and_then(|texts| texts.get_mut(index)) else { continue };
            *held = Some(if ruled { described_text(&text) } else { text });
        }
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
            let said = texts.iter_mut().map(|text| text.take().filter(|written| !written.trim().is_empty()));
            for (held, written) in scan.lined.iter_mut().zip(said) {
                held.text = written.unwrap_or_else(|| std::mem::take(&mut held.text));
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
        self.desks.free(place);
    }

    fn taken_a_turn(&self) -> usize {
        self.places.len()
    }
}

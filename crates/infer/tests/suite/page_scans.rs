use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

use sift_core::page::{PageEnd, PageTask};
use sift_infer::outlines::PageOutliner;
use sift_infer::page_regions::PageRegion;
use sift_infer::patches::Raster;
use sift_infer::prompting::ReadingAsk;
use sift_infer::reading::PageLoop;
use sift_infer::regions::{ReaderBatching, RegionAsked, RegionReader};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_model::package::Device;
use sift_proto::message::{Message, ModelWork};
use sift_proto::page::Picture;
use sift_proto::reading::{PageMessage, ReadingPlaces, SCAN_LONGEST};
use sift_proto::stream::{receive, send};
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};
use sift_testkit::vouched::{PaperFiles, joined, papers_in};

use crate::Tested;
use crate::binary::{Worker, hello, run};
use crate::layout_package::{LayoutBench, layout_bench};
use crate::reading_decoder::{Bench, bench};
use crate::rig::runtime_folder;

const WIDE: u32 = 96;
const TALL: u32 = 80;
const REGION_WORDS: usize = 6;
const LABEL_SETS: [[&str; 3]; 4] = [
    ["table", "text", "image"],
    ["chart", "text", "inline_formula"],
    ["text", "seal", "display_formula"],
    ["number", "text", "footer"],
];
pub(crate) const SIZES: ScanSizes = ScanSizes { places: 3, rows: 4, region_words: REGION_WORDS };
const THIN_WIDE: u32 = 4096;
const THIN_TALL: u32 = 12;

pub(crate) fn page(seed: u64) -> Result<Picture, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(seed);
    let count = WIDE.saturating_mul(TALL).saturating_mul(3);
    let pixels = (0..count).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect();
    Ok(Picture::new(WIDE, TALL, pixels)?)
}

pub(crate) struct Models {
    layout: LayoutBench,
    reading: Bench,
}

impl Models {
    pub(crate) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self { layout: layout_bench(PLAN_SIDE, CellScores::Varied)?, reading: bench()? })
    }

    pub(crate) fn folders(&self) -> [std::path::PathBuf; 2] {
        [self.reading.folder(), self.layout.folder()]
    }

    pub(crate) const fn names(&self) -> [sift_core::hash::ContentHash; 2] {
        [self.reading.package.name(), self.layout.package.name()]
    }

    pub(crate) fn outliner(&self) -> Result<PageOutliner, Box<dyn std::error::Error>> {
        Ok(PageOutliner::of(sift_testkit::runtime::shared()?, &self.layout.package, Device::Cpu)?)
    }

    pub(crate) fn reader(&self) -> Result<RegionReader, Box<dyn std::error::Error>> {
        let batching = ReaderBatching::whole(8);
        Ok(RegionReader::of(sift_testkit::runtime::shared()?, &self.reading.package, Device::Cpu, batching)?)
    }

    pub(crate) fn scanned(
        &self,
        pages: &[Picture],
        labels: [&str; 3],
    ) -> Result<Vec<PageMessage>, Box<dyn std::error::Error>> {
        self.scanned_at(pages, labels, SIZES)
    }

    fn scanned_at(
        &self,
        pages: &[Picture],
        labels: [&str; 3],
        sizes: ScanSizes,
    ) -> Result<Vec<PageMessage>, Box<dyn std::error::Error>> {
        let labels = labels.map(str::to_owned).to_vec();
        read_through(ScanReader::new(self.outliner()?, self.reader()?, labels, sizes), pages, sizes.places)
    }
}

pub(crate) fn read_through(
    mut scans: ScanReader,
    pages: &[Picture],
    places: usize,
) -> Result<Vec<PageMessage>, Box<dyn std::error::Error>> {
    let mut desk = PageLoop::new(places, 64);
    for (id, picture) in (1_u64..).zip(pages) {
        assert!(desk.take(id, PageTask::Page, picture.clone()), "page {id} finds no place to wait");
    }
    let mut seen = Vec::new();
    for _ in 0..64 {
        seen.extend(desk.turn(&mut scans).map_err(|unread| unread.error)?);
        if desk.idle() {
            break;
        }
    }
    Ok(seen)
}

fn span(corners: &[f32], first: usize, most: usize) -> [usize; 2] {
    let along = corners.iter().skip(first).step_by(2).copied();
    let low = along.clone().fold(f32::MAX, f32::min).max(0.0);
    let high = along.fold(f32::MIN, f32::max).max(0.0);
    let real = |value: usize| f32::from(u16::try_from(value).unwrap_or(u16::MAX));
    let floor = (0..=most).take_while(|value| real(*value) <= low).last().unwrap_or(0);
    let ceiling = (0..=most).find(|value| real(*value) >= high).unwrap_or(most);
    [floor, ceiling]
}

fn ask_of(label: &str) -> Option<ReadingAsk> {
    match label {
        "table" => Some(ReadingAsk::Table),
        "chart" => Some(ReadingAsk::Chart),
        "display_formula" | "inline_formula" => Some(ReadingAsk::Formula),
        "image" | "seal" | "number" => None,
        _ => Some(ReadingAsk::Text),
    }
}

pub(crate) struct Alone<'a> {
    pub(crate) reader: &'a mut RegionReader,
    pub(crate) page: &'a Picture,
    pub(crate) labels: [&'a str; 3],
    pub(crate) most: usize,
}

impl Alone<'_> {
    pub(crate) fn read(&mut self, region: &PageRegion) -> Result<PageBack, Box<dyn std::error::Error>> {
        let unread = PageBack { text: String::new(), end: PageEnd::Whole };
        let Some(ask) = ask_of(self.labels.get(region.kind).copied().unwrap_or("")) else { return Ok(unread) };
        self.asked(region, ask)
    }

    pub(crate) fn asked(
        &mut self,
        region: &PageRegion,
        ask: ReadingAsk,
    ) -> Result<PageBack, Box<dyn std::error::Error>> {
        let (wide, tall) = (usize::try_from(self.page.width())?, usize::try_from(self.page.height())?);
        let ([left, right], [top, bottom]) = (span(&region.corners, 0, wide), span(&region.corners, 1, tall));
        let (width, height) = (right.saturating_sub(left), bottom.saturating_sub(top));
        if width < 4 || height < 4 || !self.reader.takes(height, width) {
            return Ok(PageBack { text: String::new(), end: PageEnd::Whole });
        }
        let lines = self.page.pixels().chunks(wide.saturating_mul(3)).skip(top).take(height);
        let cut = |line: &[u8]| {
            line.iter().skip(left.saturating_mul(3)).take(width.saturating_mul(3)).copied().collect::<Vec<u8>>()
        };
        let pixels: Vec<u8> = lines.flat_map(cut).collect();
        let asked = RegionAsked { raster: Raster { height, width, pixels: &pixels }, ask };
        let words = self.reader.words(&[asked])?.into_iter().next().unwrap_or_default();
        let written = self.reader.worded(&words)?;
        let end = if words.len() < self.most { PageEnd::Whole } else { PageEnd::AtBound };
        Ok(PageBack { text: format!("{written}\n\n"), end })
    }
}

pub(crate) fn page_of(regions: Vec<PageBack>) -> PageBack {
    let end = regions.iter().map(|region| region.end).find(|end| *end != PageEnd::Whole).unwrap_or(PageEnd::Whole);
    PageBack { text: regions.into_iter().map(|region| region.text).collect(), end }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct PageBack {
    pub(crate) text: String,
    pub(crate) end: PageEnd,
}

pub(crate) fn text_of(answers: &[PageMessage], wanted: u64) -> Option<PageBack> {
    answers.iter().find_map(|message| match message {
        PageMessage::Seen { id, seen } if *id == wanted => Some(PageBack { text: seen.text.clone(), end: seen.end }),
        PageMessage::Seen { .. }
        | PageMessage::Look { .. }
        | PageMessage::TakeBack { .. }
        | PageMessage::Alive { .. } => None,
    })
}

#[test]
fn a_page_comes_back_as_its_regions_read_one_by_one_in_their_order_whoever_sits_beside_it() -> Tested {
    let models = Models::new()?;
    let pages = [page(5)?, page(6)?, page(7)?];
    let (mut outliner, mut reader) = (models.outliner()?, models.reader()?.bounded(REGION_WORDS));
    let mut kinds = Vec::new();
    for labels in LABEL_SETS {
        let seen = models.scanned(&pages, labels)?;
        for (id, picture) in (1_u64..).zip(&pages) {
            let raster =
                Raster { height: usize::try_from(TALL)?, width: usize::try_from(WIDE)?, pixels: picture.pixels() };
            let regions = outliner.regions(&[raster])?.into_iter().next().unwrap_or_default();
            kinds.extend(regions.iter().map(|region| region.kind));
            let mut alone = Alone { reader: &mut reader, page: picture, labels, most: REGION_WORDS };
            let read: Result<Vec<PageBack>, _> = regions.iter().map(|region| alone.read(region)).collect();
            let wanted = page_of(read?);
            assert_eq!(text_of(&seen, id), Some(wanted), "page {id} with {labels:?}");
        }
        let single = models.scanned(&pages[..1], labels)?;
        assert_eq!(text_of(&single, 1), text_of(&seen, 1));
    }
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds, [0, 2]);
    Ok(())
}

#[test]
fn a_page_taken_back_while_its_regions_wait_and_are_read_leaves_no_word_in_the_page_after_it() -> Tested {
    let models = Models::new()?;
    let labels = LABEL_SETS.get(1).copied().unwrap_or_default();
    let pages = [page(5)?, page(6)?, page(7)?, page(8)?];
    let mut alone = Vec::new();
    for picture in &pages {
        alone.push(text_of(&models.scanned(std::slice::from_ref(picture), labels)?, 1));
    }
    let slow = ReaderBatching { room: 2, ..ReaderBatching::whole(8) };
    let reader = RegionReader::of(sift_testkit::runtime::shared()?, &models.reading.package, Device::Cpu, slow)?;
    let sizes = ScanSizes { rows: 1, ..SIZES };
    let mut scans = ScanReader::new(models.outliner()?, reader, labels.map(str::to_owned).to_vec(), sizes);
    let mut desk = PageLoop::new(sizes.places, 64);
    for (id, picture) in (1_u64..).zip(pages.iter().take(3)) {
        assert!(desk.take(id, PageTask::Page, picture.clone()), "page {id} finds no place to wait");
    }
    let mut seen = desk.turn(&mut scans).map_err(|unread| unread.error)?;
    assert_eq!((seen.len(), desk.take_back(1, &mut scans)), (0, true));
    assert!(desk.take(4, PageTask::Page, page(8)?), "the place taken back is free again");
    for _ in 0..256 {
        seen.extend(desk.turn(&mut scans).map_err(|unread| unread.error)?);
        if desk.idle() {
            break;
        }
    }
    let read = [1, 2, 3, 4].map(|id| text_of(&seen, id));
    let mut wanted = alone.into_iter();
    assert_eq!(read, [None, wanted.nth(1).flatten(), wanted.next().flatten(), wanted.next().flatten()]);
    Ok(())
}

fn alone_read(
    models: &Models,
    picture: &Picture,
    labels: [&str; 3],
    most: usize,
) -> Result<PageBack, Box<dyn std::error::Error>> {
    let (mut outliner, mut reader) = (models.outliner()?, models.reader()?.bounded(most));
    let (height, width) = (usize::try_from(picture.height())?, usize::try_from(picture.width())?);
    let found = outliner.regions(&[Raster { height, width, pixels: picture.pixels() }])?;
    let mut alone = Alone { reader: &mut reader, page: picture, labels, most };
    let read: Result<Vec<PageBack>, _> = found.iter().flatten().map(|region| alone.read(region)).collect();
    Ok(page_of(read?))
}

#[test]
fn a_page_ends_at_the_bound_when_one_of_its_regions_was_cut_there_and_whole_when_none_was() -> Tested {
    let models = Models::new()?;
    let (labels, picture) = (LABEL_SETS.first().copied().unwrap_or_default(), page(2)?);
    for (most, end) in [(40, PageEnd::Whole), (REGION_WORDS, PageEnd::AtBound)] {
        let wanted = alone_read(&models, &picture, labels, most)?;
        let sizes = ScanSizes { region_words: most, ..SIZES };
        let seen = models.scanned_at(std::slice::from_ref(&picture), labels, sizes)?;
        assert_eq!((text_of(&seen, 1), wanted.end), (Some(wanted), end), "at most {most} words a region");
    }
    Ok(())
}

#[test]
fn a_region_too_thin_to_read_is_left_out_and_the_pages_beside_it_are_read() -> Tested {
    let models = Models::new()?;
    let labels = LABEL_SETS.get(1).copied().unwrap_or_default();
    let mut seeded = Seeded::new(9);
    let count = THIN_WIDE.saturating_mul(THIN_TALL).saturating_mul(3);
    let ribbon: Picture =
        Picture::new(THIN_WIDE, THIN_TALL, (0..count).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect())?;
    let pages = [ribbon.clone(), page(5)?];
    let seen = models.scanned(&pages, labels)?;
    for (id, picture) in (1_u64..).zip(&pages) {
        assert_eq!(text_of(&seen, id), Some(alone_read(&models, picture, labels, REGION_WORDS)?), "page {id}");
    }
    let reader = models.reader()?;
    let (mut outliner, wide, tall) = (models.outliner()?, usize::try_from(THIN_WIDE)?, usize::try_from(THIN_TALL)?);
    let found = outliner.regions(&[Raster { height: tall, width: wide, pixels: ribbon.pixels() }])?;
    let sides = found.iter().flatten().map(|region| [span(&region.corners, 0, wide), span(&region.corners, 1, tall)]);
    let thin = |[[left, right], [top, bottom]]: &[[usize; 2]; 2]| {
        !reader.takes(bottom.saturating_sub(*top), right.saturating_sub(*left))
    };
    let unread: Vec<[[usize; 2]; 2]> = sides.filter(thin).collect();
    assert_eq!(unread.len(), 4);
    let tall_enough = unread.iter().filter(|[_, [top, bottom]]| bottom.saturating_sub(*top) >= 4);
    assert_eq!(tall_enough.count(), 2);
    Ok(())
}

#[test]
fn a_reader_of_scans_takes_every_waiting_page_in_one_turn() -> Tested {
    let models = Models::new()?;
    let labels = LABEL_SETS.first().copied().unwrap_or_default().map(str::to_owned).to_vec();
    let mut scans = ScanReader::new(models.outliner()?, models.reader()?, labels, SIZES);
    let mut desk = PageLoop::new(SIZES.places, 64);
    for (id, seed) in [(1_u64, 5_u64), (2, 6), (3, 7)] {
        assert!(desk.take(id, PageTask::Page, page(seed)?), "page {id} finds no place to wait");
    }
    let ended = desk.turn(&mut scans).map_err(|unread| unread.error)?.len();
    assert_eq!(desk.at_work().len().saturating_add(ended), 3);
    Ok(())
}

fn started(models: &Models, given: &[&OsStr]) -> Result<Command, Box<dyn std::error::Error>> {
    let (reader, layout) = (models.reading.folder(), models.layout.folder());
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.args(["--threads", "2"]);
    command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(&reader).arg("--layout").arg(&layout);
    command.args(given);
    Ok(command)
}

fn assert_reads(
    models: &Models,
    token: &str,
    to: &mut impl Write,
    mut from: impl Read,
) -> Result<(), Box<dyn std::error::Error>> {
    send(to, &hello(token))?;
    let Some(Message::Ready(described)) = receive(&mut from)? else { return Err("the worker was not ready".into()) };
    assert_eq!(described.work, ModelWork::Reads(ReadingPlaces { count: 8, longest: SCAN_LONGEST }));
    assert_eq!(described.front, models.reading.package.name());
    let picture = Picture::new(3, 3, vec![200; 27])?;
    send(to, &Message::Page(PageMessage::Look { id: 7, task: PageTask::Page, picture }))?;
    let mut answered = Vec::new();
    while let Some(message) = receive(&mut from)? {
        let Message::Page(answer) = message else { continue };
        let ended = matches!(answer, PageMessage::Seen { .. });
        answered.push(answer);
        if ended {
            break;
        }
    }
    send(to, &Message::Bye)?;
    let wanted = PageBack { text: String::new(), end: PageEnd::Whole };
    assert_eq!(text_of(&answered, 7), Some(wanted));
    Ok(())
}

#[test]
fn the_worker_program_given_both_packages_checks_them_and_answers_a_page_too_small_to_hold_a_region() -> Tested {
    let models = Models::new()?;
    let mut command = started(&models, &[])?;
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let (mut to, from) = (child.stdin.take().ok_or("stdin")?, child.stdout.take().ok_or("stdout")?);
    assert_reads(&models, "", &mut to, from)?;
    assert_eq!(child.wait()?.code(), Some(0));
    drop(to);
    Ok(())
}

#[test]
fn the_worker_program_given_both_packages_and_an_address_reads_a_page_over_tls() -> Tested {
    let (models, folder) = (Models::new()?, tempfile::tempdir()?);
    let PaperFiles { certificate, key } = papers_in(folder.path())?;
    let given = ["--listen", "127.0.0.1:0", "--token", "right", "--certificate"].map(OsStr::new);
    let papers = [certificate.as_os_str(), OsStr::new("--key"), key.as_os_str()];
    let mut command = started(&models, &[given.as_slice(), &papers].concat())?;
    let mut worker = Worker(command.stdin(Stdio::null()).stderr(Stdio::piped()).spawn()?);
    let mut said = String::new();
    BufReader::new(worker.0.stderr.take().ok_or("stderr")?).read_line(&mut said)?;
    let address = said.split(' ').nth(3).ok_or_else(|| said.clone())?;
    let link = joined(address)?;
    assert_reads(&models, "right", &mut link.clone(), link)
}

#[test]
fn a_reading_model_started_without_its_layout_model_is_told_to_give_it() -> Tested {
    let models = Models::new()?;
    let ran = run(&models.reading.folder(), &[], &[hello("")])?;
    assert_eq!(ran.code, Some(1));
    let said = "sift-model: a reading model finds a page's regions with its layout model: give --layout FOLDER, the \
                package of that model\n";
    assert_eq!(ran.errors, said);
    let (reader, layout) = (models.reading.folder(), models.layout.folder());
    let swapped = run(&layout, &["--layout", &layout.to_string_lossy()], &[hello("")])?;
    let none = "sift-model: --layout goes with the package of a reading model, and the package given is none\n";
    assert_eq!((swapped.code, swapped.errors.as_str()), (Some(1), none));
    let twice = run(&reader, &["--layout", &reader.to_string_lossy()], &[hello("")])?;
    let unlaid = "sift-model: the folder given as --layout holds no package of a layout model\n";
    assert_eq!((twice.code, twice.errors.as_str()), (Some(1), unlaid));
    Ok(())
}

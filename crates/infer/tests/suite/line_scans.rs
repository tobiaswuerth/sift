use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::{ContentHash, Hashing};
use sift_core::page::{FOOTER_BEGIN, PageEnd, PageTask};
use sift_core::time::{Clock, Deadline};
use sift_infer::outlines::PageOutliner;
use sift_infer::reading::PageLoop;
use sift_infer::regions::{ReaderBatching, RegionReader};
use sift_infer::scans::{ScanReader, ScanSizes};
use sift_model::lines_package::LinesPackage;
use sift_model::package::Device;
use sift_proto::message::Message;
use sift_proto::page::Picture;
use sift_proto::reading::PageMessage;
use sift_proto::stream::{receive, send};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};
use sift_testkit::tiny_lines::{LinePut, lined_page};

use crate::Tested;
use crate::binary::{hello, run};
use crate::layout_package::{LayoutBench, layout_bench};
use crate::line_package::{LinesBench, lines_bench};
use crate::reading_decoder::{Bench, bench};
use crate::rig::runtime_folder;

const TALL: usize = 1024;
const WIDE: usize = 768;
const CLOSE_SIDE: usize = 192;
const SIZES: ScanSizes = ScanSizes { places: 3, rows: 4, region_words: 6 };
const READ_OF_PAPER: &str = "word35 word35 word35 word35 word35 word35";
const READ_OF_NOISE: &str = "word33 word35 word33 word33 word33 word33";
const NOISE: [[usize; 2]; 2] = [[52, 130], [470, 562]];
pub(crate) const DRAWN: [LinePut<'static>; 5] = [
    LinePut { text: "cab d", left: 90, top: 240 },
    LinePut { text: "dab", left: 90, top: 300 },
    LinePut { text: "a-b", left: 480, top: 260 },
    LinePut { text: "bad", left: 300, top: 500 },
    LinePut { text: "d-a", left: 90, top: 760 },
];

pub(crate) struct LinedModels {
    pub(crate) layout: LayoutBench,
    reading: Bench,
    lines: LinesBench,
}

struct WorkerRead {
    weights: ContentHash,
    device: String,
    texts: Vec<String>,
}

fn pictured(pixels: Vec<u8>) -> Result<Picture, Box<dyn std::error::Error>> {
    Ok(Picture::new(u32::try_from(WIDE)?, u32::try_from(TALL)?, pixels)?)
}

pub(crate) fn drawn(lines: &[LinePut<'_>]) -> Result<Picture, Box<dyn std::error::Error>> {
    pictured(lined_page(TALL, WIDE, lines))
}

pub(crate) fn drawn_beside_noise() -> Result<Picture, Box<dyn std::error::Error>> {
    let mut seeded = Seeded::new(5);
    let mut pixels = lined_page(TALL, WIDE, &DRAWN);
    let [rows, columns] = NOISE.map(|[from, to]| from..to);
    for (place, dot) in pixels.chunks_mut(3).enumerate() {
        if rows.contains(&place.div_euclid(WIDE)) && columns.contains(&place.rem_euclid(WIDE)) {
            dot.fill(u8::try_from(seeded.below(256)).unwrap_or(0));
        }
    }
    pictured(pixels)
}

fn told(answers: Vec<PageMessage>) -> Vec<String> {
    let mut texts = BTreeMap::new();
    for answer in answers {
        let PageMessage::Seen { id, seen } = answer else { continue };
        if seen.end != PageEnd::InLoop {
            texts.insert(id, seen.text);
        }
    }
    texts.into_values().collect()
}

impl LinedModels {
    pub(crate) fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Self::of(layout_bench(PLAN_SIDE, CellScores::Varied)?)
    }

    fn of(layout: LayoutBench) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self { layout, reading: bench()?, lines: lines_bench()? })
    }

    fn folders(&self) -> [PathBuf; 3] {
        let detector = self.lines.package.pieces().detector;
        [self.reading.folder(), self.layout.folder(), detector.parent().map_or_else(PathBuf::new, PathBuf::from)]
    }

    fn worker(&self, pages: &[Picture]) -> Result<WorkerRead, Box<dyn std::error::Error>> {
        let [reader, layout, letters] = self.folders();
        let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
        command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(reader).arg("--layout").arg(layout);
        command
            .args(["--threads", "2"])
            .arg("--lines")
            .arg(letters)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn()?;
        let (mut to, mut from) = (child.stdin.take().ok_or("stdin")?, child.stdout.take().ok_or("stdout")?);
        send(&mut to, &hello(""))?;
        let Some(Message::Ready(described)) = receive(&mut from)? else {
            return Err("the worker was not ready".into());
        };
        for (id, picture) in (1_u64..).zip(pages) {
            let look = PageMessage::Look { id, task: PageTask::Page, picture: picture.clone() };
            send(&mut to, &Message::Page(look))?;
        }
        let mut answers = Vec::new();
        while answers.len() < pages.len() {
            let Message::Page(answer) = receive(&mut from)?.ok_or("the worker ended without an answer")? else {
                continue;
            };
            answers.extend(Some(answer).filter(|answer| matches!(answer, PageMessage::Seen { .. })));
        }
        send(&mut to, &Message::Bye)?;
        child.wait()?;
        Ok(WorkerRead { weights: described.weights, device: described.device, texts: told(answers) })
    }

    fn scanned(&self, pages: &[Picture], labels: [&str; 3]) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        self.scanned_with(pages, labels, None)
    }

    pub(crate) fn scanned_with(
        &self,
        pages: &[Picture],
        labels: [&str; 3],
        describer: Option<RegionReader>,
    ) -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let runtime = sift_testkit::runtime::shared()?;
        let outliner = PageOutliner::of(runtime, &self.layout.package, Device::Cpu)?;
        let reader = RegionReader::of(runtime, &self.reading.package, Device::Cpu, ReaderBatching::whole(8))?;
        let labels = labels.map(str::to_owned).to_vec();
        let mut scans = ScanReader::new(outliner, reader, labels, SIZES).lined(self.lines.reader()?);
        if let Some(describer) = describer {
            scans = scans.described(describer, 2);
        }
        let mut desk = PageLoop::new(SIZES.places, 64);
        for (id, picture) in (1_u64..).zip(pages) {
            assert!(desk.take(id, PageTask::Page, picture.clone()), "page {id} finds no place to wait");
        }
        let mut answers = Vec::new();
        for _ in 0..64 {
            answers.extend(desk.turn(&mut scans).map_err(|unread| unread.error)?);
            if desk.idle() {
                break;
            }
        }
        Ok(told(answers))
    }
}

#[test]
fn a_page_s_text_is_read_from_its_lines_and_its_tables_and_formulas_by_the_reader() -> Tested {
    let models = LinedModels::new()?;
    let formula = format!("$${READ_OF_PAPER}$$\n\n");
    let wanted = format!("{}bad\n\n{READ_OF_NOISE}\n\n{READ_OF_PAPER}", formula.repeat(4));
    assert_eq!(models.scanned(&[drawn_beside_noise()?], ["table", "text", "display_formula"])?, [wanted]);
    let footed = models.scanned(&[drawn(&DRAWN)?], ["header", "text", "footer"])?;
    assert_eq!(footed, [format!("bad{FOOTER_BEGIN}d-a\n\na-b\n\ncab d\ndab")]);
    Ok(())
}

#[test]
fn a_table_that_lies_mostly_in_another_is_read_once() -> Tested {
    let models = LinedModels::of(layout_bench(CLOSE_SIDE, CellScores::Alike)?)?;
    let read = models.scanned(&[drawn(&[])?], ["table"; 3])?;
    let tables: Vec<usize> = read.iter().map(|text| text.matches(READ_OF_PAPER).count()).collect();
    assert_eq!(tables, [1]);
    Ok(())
}

#[test]
fn pages_read_side_by_side_by_their_lines_keep_their_own_words() -> Tested {
    let models = LinedModels::new()?;
    let pages = [drawn(&DRAWN)?, drawn(&[])?, drawn(DRAWN.get(3..).unwrap_or(&[]))?];
    let tables = format!("{READ_OF_PAPER}\n\n{READ_OF_PAPER}");
    let first = format!("d-a\n\na-b\n\ncab d\ndab\n\nbad\n\n{tables}");
    let wanted = [first, tables.clone(), format!("d-a\n\nbad\n\n{tables}")];
    assert_eq!(models.scanned(&pages, ["table", "text", "text"])?, wanted);
    assert_eq!(models.scanned(&[drawn(&[])?], ["text"; 3])?, [""]);
    Ok(())
}

#[test]
fn the_worker_program_given_the_line_model_reads_pages_by_their_lines() -> Tested {
    let models = LinedModels::new()?;
    let read = models.worker(&[drawn(&DRAWN)?])?;
    assert_eq!(read.texts, ["d-a\n\na-b\n\ncab d\ndab\n\nbad"]);
    let mut hashing = Hashing::default();
    for name in [models.reading.package.name(), models.layout.package.name(), models.lines.package.name()] {
        hashing.add(name.bytes());
    }
    assert_eq!(read.weights, hashing.done());
    assert!(read.device.ends_with(", with a line model"), "{}", read.device);
    Ok(())
}

#[test]
fn a_line_model_that_is_none_or_was_altered_or_comes_without_the_layout_model_is_refused() -> Tested {
    let models = LinedModels::new()?;
    let [reader, layout, letters] = models.folders();
    let given = [&layout, &letters].map(|folder| folder.to_string_lossy().into_owned());
    let [beside, lines] = given.each_ref().map(String::as_str);
    let alone = run(&reader, &["--lines", lines], &[hello("")])?;
    assert!(alone.errors.contains("--layout <LAYOUT>"), "{}", alone.errors);
    let other = run(&reader, &["--layout", beside, "--lines", beside], &[hello("")])?;
    let none = "sift-model: the folder given as --lines holds no package of a line model\n";
    assert_eq!((other.code, other.errors.as_str()), (Some(1), none));
    fs::write(letters.join("reference.json"), "{\"lines\":[]}")?;
    let altered = run(&reader, &["--layout", beside, "--lines", lines], &[hello("")])?;
    assert!(altered.errors.contains("but its contents hash to"), "{}", altered.errors);
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    let named = LinesPackage::identity(&Disk::from(clock), &letters, deadline)?.to_string();
    let renamed = letters.with_file_name(named);
    fs::rename(&letters, &renamed)?;
    let untrue = run(&reader, &["--layout", beside, "--lines", &renamed.to_string_lossy()], &[hello("")])?;
    assert!(untrue.errors.contains("it states {\"lines\":[]} for the drawn line, where"), "{}", untrue.errors);
    Ok(())
}

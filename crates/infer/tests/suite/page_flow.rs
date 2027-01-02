use std::collections::BTreeMap;
use std::error::Error;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_infer::line_reader::LinesReader;
use sift_infer::outlines::PageOutliner;
use sift_infer::rounding::Shapes;
use sift_infer::session::lining::{FramesRead, LineNetworks, Lining, PictureFed, SpotsFound};
use sift_infer::session::opening::ReaderRoute;
use sift_infer::session::{Breakdown, Runtime};
use sift_infer::work::page_desk::{PageDesk, PageGiven, PageJob, PagesTurned};
use sift_model::package::Device;
use sift_proto::calls::{CallWork, OutlinedRegion};
use sift_proto::page::Picture;
use sift_proto::worker::{ModelKind, WorkerNews, WorkerOrder};
use sift_testkit::runtime::shared;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_layout::{CellScores, PLAN_SIDE};
use sift_testkit::tiny_lines::{LinePut, lined_page};

use crate::Tested;
use crate::layout_package::{LayoutBench, layout_bench};
use crate::line_package::{LinesBench, SMALL_REACH, lines_bench, lines_bench_of};
use crate::page_run::{A_TURN, laid, outlined_at, outlined_pages, turned};
use crate::talk::{HELD, Talk, called, greeted, loading};

const WIDE: usize = 768;
const TALL: usize = 640;
const LINES: u32 = 2;
const PAGES: usize = 4;
const LETTERS: usize = 6;
const FIRST_LETTER: usize = 2;
const DOTS_A_LETTER: usize = 4;
const PUT_OUT: &str = "the model was put out before the picture was read";

type RunsSeen = Arc<Mutex<Vec<usize>>>;

struct WidthBound {
    networks: Lining,
    runs: RunsSeen,
}

impl LineNetworks for WidthBound {
    fn spots(&mut self, sheet: &PictureFed<'_>) -> Result<SpotsFound, Breakdown> {
        self.networks.spots(sheet)
    }

    fn frames(&mut self, strips: &PictureFed<'_>, widths: &[i64], _classes: usize) -> Result<FramesRead, Breakdown> {
        locked(&self.runs).push(widths.len());
        let frames = strips.width.div_ceil(DOTS_A_LETTER);
        let letter = frames.rem_euclid(LETTERS).saturating_add(FIRST_LETTER);
        let count = frames.saturating_mul(widths.len());
        Ok(FramesRead { frames, classes: vec![i64::try_from(letter).unwrap_or(0); count], sure: vec![1.0; count] })
    }
}

struct Flow {
    layout: LayoutBench,
    lines: LinesBench,
}

fn page_of(texts: &[&str]) -> Result<Picture, Box<dyn Error>> {
    let put = |(line, text): (usize, &&'static str)| LinePut {
        text,
        left: 60,
        top: line.saturating_mul(60).saturating_add(100),
    };
    let texts: Vec<&'static str> = texts.iter().map(|text| known(text)).collect();
    let drawn: Vec<LinePut<'_>> = texts.iter().enumerate().map(put).collect();
    Ok(Picture::new(u32::try_from(WIDE)?, u32::try_from(TALL)?, lined_page(TALL, WIDE, &drawn))?)
}

const WORDS: [&str; 6] = ["d", "cab", "bad cab", "a-b dab", "cab d bad cab", "dab a-b cab d bad"];

fn known(text: &str) -> &'static str {
    WORDS.into_iter().find(|word| *word == text).unwrap_or("d")
}

impl Flow {
    fn begun() -> Result<Self, Box<dyn Error>> {
        Ok(Self { layout: layout_bench(PLAN_SIDE, CellScores::Varied)?, lines: lines_bench()? })
    }

    fn desk(&self) -> Result<PageDesk, Box<dyn Error>> {
        let outliner = PageOutliner::of(shared()?, &self.layout.package, Device::Cpu)?;
        let texts = vec!["text".to_owned(); self.layout.package.recipe().labels.len()];
        Ok(PageDesk::new(outliner, texts))
    }

    fn width_bound(&self, runtime: &Runtime) -> Result<(LinesReader, RunsSeen), Box<dyn Error>> {
        let runs = RunsSeen::default();
        let networks = Lining::open(runtime, &self.lines.package.pieces(), ReaderRoute::Processor)?;
        let bound = WidthBound { networks, runs: Arc::clone(&runs) };
        Ok((LinesReader::over(Box::new(bound), &self.lines.package, 1, Shapes::Exact), runs))
    }
}

fn texts(regions: &[OutlinedRegion]) -> Vec<&str> {
    regions.iter().map(|region| region.text.as_str()).collect()
}

#[test]
fn a_page_s_lines_are_read_the_same_whatever_other_pages_wait_or_run_beside_it() -> Tested {
    let flow = Flow::begun()?;
    let pages =
        [page_of(&["cab", "d"])?, page_of(&["dab a-b cab d bad", "cab d bad cab", "bad cab"])?, page_of(&["a-b dab"])?];
    let (mut reader, _) = flow.width_bound(shared()?)?;
    let mut desk = flow.desk()?;
    let mut alone = Vec::new();
    for page in &pages {
        alone.extend(outlined_pages(&mut desk, Some(&mut reader), std::slice::from_ref(page))?);
    }
    let told: Vec<Vec<&str>> = alone.iter().map(|regions| texts(regions)).collect();
    assert!(told.iter().all(|page| page.iter().any(|text| !text.is_empty())), "{told:?}");
    assert_ne!(told.first(), told.get(1));
    assert_eq!(outlined_pages(&mut desk, Some(&mut reader), &pages)?, alone);
    let mut read = BTreeMap::new();
    for call in [2, 3, 1] {
        let page = pages.get(usize::try_from(call - 1)?).ok_or("a page")?;
        laid(&mut desk, call, std::slice::from_ref(page), Some(LINES))?;
        let done = turned(&mut desk, Some(&mut reader))?.outlined;
        read.extend(done.into_iter().map(|one| (one.call, one.regions)));
    }
    read.extend(outlined_at(&mut desk, Some(&mut reader))?);
    assert_eq!(read.into_values().collect::<Vec<_>>(), alone);
    Ok(())
}

#[test]
fn no_run_of_the_recogniser_holds_lines_of_two_pages() -> Tested {
    let flow = Flow::begun()?;
    let (mut reader, runs) = flow.width_bound(shared()?)?;
    let pages = vec![page_of(&["cab", "cab", "cab"])?; PAGES];
    outlined_pages(&mut flow.desk()?, Some(&mut reader), &pages)?;
    assert_eq!(*locked(&runs), vec![3; PAGES]);
    Ok(())
}

#[test]
fn a_turn_finds_the_layout_of_one_page_however_many_wait_and_reads_the_page_that_is_furthest_first() -> Tested {
    let flow = Flow::begun()?;
    let mut reader = flow.lines.reader()?;
    let mut desk = flow.desk()?;
    laid(&mut desk, 1, &vec![page_of(&["cab"])?; PAGES], Some(LINES))?;
    let mut seen = Vec::new();
    while desk.waits() {
        let PagesTurned { outlined, jobs, lineless } = desk.turn(Some(&mut reader))?;
        assert_eq!(lineless, Vec::<u64>::new());
        let found: Vec<u64> = jobs.iter().map(PageJob::call).collect();
        seen.push([found, outlined.iter().map(|page| page.call).collect()]);
        for job in jobs {
            desk.take(job.done()?);
        }
    }
    let wanted = (1..=4).flat_map(|call| [[vec![call], Vec::new()], [Vec::new(), vec![call]]]);
    assert_eq!(seen, wanted.collect::<Vec<[Vec<u64>; 2]>>());
    Ok(())
}

#[test]
fn what_a_turn_took_is_charged_to_its_own_page_whatever_pages_wait_beside_it() -> Tested {
    let flow = Flow::begun()?;
    let mut reader = flow.lines.reader()?;
    let mut desk = flow.desk()?;
    laid(&mut desk, 1, &vec![page_of(&["cab"])?; 2], Some(LINES))?;
    let mut jobs = desk.turn(Some(&mut reader))?.jobs;
    for job in &mut jobs {
        job.charge(300);
    }
    let second = desk.turn(Some(&mut reader))?.jobs;
    jobs.extend(second.into_iter().map(|mut job| {
        job.charge(7);
        job
    }));
    for job in jobs {
        desk.take(job.done()?);
    }
    let mut told = Vec::new();
    while desk.waits() {
        told.extend(desk.turn(Some(&mut reader))?.outlined.iter().map(|page| [page.call, page.micros]));
    }
    assert_eq!(told, [[1, 300], [2, 7]]);
    Ok(())
}

#[test]
fn a_page_that_no_turn_has_looked_at_yet_takes_no_charge() -> Tested {
    let flow = Flow::begun()?;
    let mut reader = flow.lines.reader()?;
    let mut desk = flow.desk()?;
    let mut unlaid = desk.asked(PageGiven { call: 1, picture: page_of(&["cab"])?, lines: Some(LINES) });
    unlaid.charge(300);
    desk.take(unlaid.done()?);
    let mut told = Vec::new();
    while desk.waits() {
        let PagesTurned { outlined, jobs, .. } = desk.turn(Some(&mut reader))?;
        told.extend(outlined.iter().map(|page| [page.call, page.micros]));
        for job in jobs {
            desk.take(job.done()?);
        }
    }
    assert_eq!(told, [[1, 0]]);
    Ok(())
}

#[test]
fn a_page_without_lines_is_told_in_its_turn_and_one_whose_line_model_is_lost_is_named() -> Tested {
    let flow = Flow::begun()?;
    let mut desk = flow.desk()?;
    let page = page_of(&["cab"])?;
    for (call, lines) in [(1, None), (2, Some(LINES)), (3, None)] {
        laid(&mut desk, call, std::slice::from_ref(&page), lines)?;
    }
    assert_eq!(desk.lines_wanted(), None);
    let first: Vec<u64> = desk.turn(None)?.outlined.iter().map(|one| one.call).collect();
    assert_eq!((first, desk.lines_wanted()), (vec![1], Some(LINES)));
    let second = desk.turn(None)?;
    assert_eq!((second.lineless, second.outlined.len(), desk.held()), (vec![2], 0, vec![3]));
    Ok(())
}

#[test]
fn a_line_model_that_is_gone_between_two_turns_costs_each_page_that_wants_it() -> Tested {
    let flow = Flow::begun()?;
    let mut reader = flow.lines.reader()?;
    let mut desk = flow.desk()?;
    laid(&mut desk, 1, &vec![page_of(&["cab"])?; 2], Some(LINES))?;
    turned(&mut desk, Some(&mut reader))?;
    assert_eq!((desk.held(), desk.lines_wanted()), (vec![2, 1], Some(LINES)));
    let lost = [desk.turn(None)?.lineless, desk.turn(None)?.lineless];
    assert_eq!((lost, desk.waits()), ([vec![1], vec![2]], false));
    Ok(())
}

#[test]
fn an_empty_desk_wants_nothing_and_turns_to_nothing() -> Tested {
    let mut desk = Flow::begun()?.desk()?;
    let turned = desk.turn(None)?;
    assert_eq!((turned.outlined.len(), turned.jobs.len(), turned.lineless.len()), (0, 0, 0));
    assert_eq!((desk.waits(), desk.lines_wanted(), outlined_at(&mut desk, None)?.len()), (false, None, 0));
    Ok(())
}

fn small(seeded: &mut Seeded) -> Result<Picture, Box<dyn Error>> {
    let [wide, tall] = [40, 60].map(|most| u32::try_from(seeded.below(most)).unwrap_or(0).saturating_add(8));
    let bytes = usize::try_from(wide.saturating_mul(tall).saturating_mul(3))?;
    Ok(Picture::new(wide, tall, seeded.bytes(bytes))?)
}

#[derive(Default)]
struct Settling {
    settled: Vec<u64>,
    read: usize,
    lost: Vec<u64>,
    leaves_after: usize,
    left: bool,
}

impl Settling {
    fn hear(&mut self, talk: &mut Talk) -> Result<bool, Box<dyn Error>> {
        let news = talk.hear()?;
        if news == (WorkerNews::Unloaded { model: HELD }) {
            return Ok(false);
        }
        if let WorkerNews::Failed { reason, .. } = news {
            return Err(reason.into());
        }
        let waits = matches!(news, WorkerNews::Waits { .. } | WorkerNews::Turned { waits: true, .. });
        if waits && !self.left {
            talk.tell(&WorkerOrder::Turn { model: HELD })?;
        }
        if let WorkerNews::Answer(answer) = &news {
            self.read = self.read.saturating_add(1);
            self.settled.push(answer.id);
        }
        if let WorkerNews::Refused { call, reason } = &news {
            self.lost.extend((reason == PUT_OUT).then_some(*call));
            self.settled.push(*call);
        }
        if self.read >= self.leaves_after && !std::mem::replace(&mut self.left, true) {
            talk.tell(&WorkerOrder::Unload { model: HELD })?;
        }
        Ok(true)
    }
}

fn settled_while_it_comes_and_goes(flow: &Flow, seed: u64) -> Result<Settling, Box<dyn Error>> {
    let mut seeded = Seeded::new(seed);
    let mut talk = greeted()?;
    let mut settling = Settling::default();
    let load = [
        loading(LINES, ModelKind::Lines, &flow.lines.folder(), crate::talk::graph_form(), 0),
        loading(HELD, ModelKind::Layout, &flow.layout.folder(), crate::talk::graph_form(), 0),
    ];
    for calls in [1..=11, 12..=26] {
        for order in &load {
            assert!(matches!(talk.asked(order)?, WorkerNews::Loaded { .. }));
        }
        for call in calls {
            let work = CallWork::Outline { pages: vec![small(&mut seeded)?], lines: Some(LINES) };
            talk.tell(&called(call, HELD, work))?;
        }
        settling.leaves_after = settling.read.saturating_add(usize::try_from(seeded.below(9))?).saturating_add(1);
        settling.left = false;
        while settling.hear(&mut talk)? {}
    }
    let ended = talk.finish()?;
    assert_eq!((ended.code, ended.errors.as_str()), (Some(0), ""));
    Ok(settling)
}

#[test]
fn every_page_is_settled_once_however_its_model_comes_and_goes_beside_the_threads() -> Tested {
    let flow = Flow::begun()?;
    for seed in [7_730, 7_731] {
        let Settling { mut settled, read, lost, .. } = settled_while_it_comes_and_goes(&flow, seed)?;
        settled.sort_unstable();
        assert_eq!(settled, (1..=26).collect::<Vec<u64>>());
        assert!(read > 0 && !lost.is_empty(), "{read} pages were read, at work when their model left were {lost:?}");
    }
    Ok(())
}

#[test]
fn a_page_asked_of_another_count_than_one_is_refused() -> Tested {
    let flow = Flow::begun()?;
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Layout, &flow.layout.folder())?;
    let page = page_of(&["cab"])?;
    for (call, pages) in [(1, Vec::new()), (2, vec![page.clone(), page])] {
        let said = talk.call(call, HELD, CallWork::Outline { pages, lines: None })?;
        let reason = "the layout model takes one page a call".to_owned();
        assert_eq!(said, WorkerNews::Refused { call, reason });
    }
    Ok(())
}

#[test]
fn a_job_names_the_call_it_prepares() -> Tested {
    let flow = Flow::begun()?;
    let job = flow.desk()?.asked(PageGiven { call: 9, picture: page_of(&["cab"])?, lines: None });
    assert_eq!(job.call(), 9);
    Ok(())
}

#[test]
fn a_page_of_small_print_is_looked_at_closer_in_a_turn_of_its_own_and_read_as_by_the_reader_alone() -> Tested {
    let words = ["cab", "a-b", "dab", "bad cab", "d"];
    let put = |(line, text)| LinePut { text, left: 60, top: 101 + 18 * line };
    let drawn: Vec<LinePut<'_>> = words.into_iter().enumerate().map(put).collect();
    let page = Picture::new(u32::try_from(WIDE)?, u32::try_from(TALL)?, lined_page(TALL, WIDE, &drawn))?;
    let lines = lines_bench_of(SMALL_REACH)?;
    let mut reader = lines.reader()?;
    let mut desk = Flow::begun()?.desk()?;
    laid(&mut desk, 1, std::slice::from_ref(&page), Some(LINES))?;
    laid(&mut desk, 2, std::slice::from_ref(&page), None)?;
    let first = turned(&mut desk, Some(&mut reader))?.outlined.len();
    assert_eq!((first, desk.held(), desk.lines_wanted()), (0, vec![2, 1], Some(LINES)));
    let second = turned(&mut desk, Some(&mut reader))?.outlined.len();
    assert_eq!((second, desk.held(), desk.lines_wanted()), (0, vec![2, 1], Some(LINES)));
    let third = turned(&mut desk, Some(&mut reader))?.outlined;
    let told = third.iter().flat_map(|one| texts(&one.regions)).flat_map(str::lines).count();
    assert_eq!((told, desk.held(), desk.lines_wanted()), (words.len(), vec![2], None));
    assert_eq!(third.first().map(|read| read.micros), Some(2 * A_TURN));
    desk.turn(None)?;
    laid(&mut desk, 3, &[page], Some(LINES))?;
    turned(&mut desk, Some(&mut reader))?;
    assert_eq!((desk.turn(None)?.lineless, desk.waits()), (vec![3], false));
    Ok(())
}

#[test]
fn a_model_that_takes_no_turns_is_not_held_for_one() -> Tested {
    let mut talk = greeted()?;
    talk.loaded(HELD, ModelKind::Lines, &lines_bench()?.folder())?;
    let reason = "the worker does not hold that model".to_owned();
    let told = talk.asked(&WorkerOrder::Turn { model: HELD })?;
    assert_eq!(told, WorkerNews::Failed { call: 0, model: HELD, reason });
    Ok(())
}

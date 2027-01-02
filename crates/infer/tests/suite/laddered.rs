use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_infer::batching::ReaderBatching;
use sift_infer::describer::describing_reader;
use sift_infer::line_reader::LinesReader;
use sift_infer::patches::{PatchBatch, PatchGrid, Patched, Raster};
use sift_infer::prompting::{PromptBatch, PromptRow, ReadingAsk};
use sift_infer::regions::{RegionAsked, RegionReader};
use sift_infer::rounding::Shapes;
use sift_infer::session::Breakdown;
use sift_infer::session::decoding::ReaderFiles;
use sift_infer::session::lining::{FramesRead, LineNetworks, Lining, PictureFed, SpotsFound};
use sift_infer::session::opening::ReaderRoute;
use sift_model::package::Device;
use sift_testkit::runtime::shared;
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny_lines::{LinePut, lined_page};

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::line_package::{LinesBench, lines_bench};
use crate::reading_decoder::{bench, processor_files};
use crate::reading_regions::reader_on;

const PATCH: usize = 2;
const MERGE: usize = 2;
const BLOCK: usize = PATCH * MERGE;
const SPLIT: ReaderBatching =
    ReaderBatching { rows: 5, sight_rows: 3, prompt_rows: 4, room: 2, hands: 1, shapes: Shapes::Laddered };
const SHOWN: [[usize; 2]; 7] = [[2, 3], [1, 2], [3, 1], [1, 1], [2, 2], [4, 3], [1, 5]];

struct Shot {
    height: usize,
    width: usize,
    pixels: Vec<u8>,
}

fn shot(seed: u64, [rows, columns]: [usize; 2]) -> Shot {
    let mut seeded = Seeded::new(seed);
    let (height, width) = (rows.saturating_mul(BLOCK), columns.saturating_mul(BLOCK));
    let count = height.saturating_mul(width).saturating_mul(3);
    let pixels = (0..count).map(|_| u8::try_from(seeded.below(256)).unwrap_or(0)).collect();
    Shot { height, width, pixels }
}

impl Shot {
    fn raster(&self) -> Raster<'_> {
        Raster { height: self.height, width: self.width, pixels: &self.pixels }
    }
}

fn shots() -> Vec<Shot> {
    (11_u64..).zip(SHOWN).map(|(seed, blocks)| shot(seed, blocks)).collect()
}

fn asked(shots: &[Shot]) -> Vec<RegionAsked<'_>> {
    shots.iter().map(|shot| RegionAsked { raster: shot.raster(), ask: ReadingAsk::Text }).collect()
}

#[test]
fn pictures_on_the_ladder_are_filled_up_to_its_step_with_patches_that_are_not_real() {
    let grid = PatchGrid { patch: PATCH, merge: MERGE, side: 3 };
    let cut: Vec<Patched> =
        [shot(1, [2, 3]), shot(2, [1, 2])].iter().filter_map(|shot| Patched::cut(&shot.raster(), grid)).collect();
    let (exact, batch) = (PatchBatch::of(&cut, grid, Shapes::Exact), PatchBatch::of(&cut, grid, Shapes::Laddered));
    assert_eq!([exact.patches, batch.patches], [24, 256]);
    assert_eq!(batch.blocks, exact.blocks);
    let real: Vec<i64> = batch.real.chunks(256).map(|row| row.iter().sum()).collect();
    assert_eq!((batch.real.len(), real), (512, vec![24, 8]));
    assert_eq!(batch.values.get(..24 * 12), exact.values.get(..24 * 12));
    assert_eq!(
        [batch.values.len(), batch.taps.len(), batch.shares.len(), batch.places.len()],
        [6144, 2048, 2048, 1024]
    );
}

#[test]
fn prompts_on_the_ladder_are_padded_on_the_left_up_to_its_step() {
    let row = |count: i64| PromptRow {
        ids: (1..=count).collect(),
        pictured: vec![0; usize::try_from(count).unwrap_or(0)],
        places: (0..count).map(|place| [place; 3]).collect(),
        next: count,
    };
    let batch = PromptBatch::of(&[row(3), row(130)], &[Vec::new(), Vec::new()], 2, Shapes::Laddered);
    assert_eq!((batch.tokens, batch.ids.len(), batch.features.len()), (256, 512, 1024));
    assert_eq!(batch.ids.get(252..256), Some(&[0, 1, 2, 3][..]));
    assert_eq!(batch.real.chunks(256).map(|real| real.iter().sum()).collect::<Vec<i64>>(), [3, 130]);
}

#[test]
fn the_pictures_of_a_call_are_seen_as_many_at_once_as_the_model_takes_and_on_the_ladder_in_powers_of_two() {
    let grid = PatchGrid { patch: PATCH, merge: MERGE, side: 0 };
    let cut: Vec<Patched> = shots().iter().filter_map(|shot| Patched::cut(&shot.raster(), grid)).collect();
    let seen = |shapes| -> Vec<PatchBatch> { ReaderBatching { shapes, ..SPLIT }.sights(&cut, grid).collect() };
    let (off, on) = (seen(Shapes::Exact), seen(Shapes::Laddered));
    let blocks = |batches: &[PatchBatch]| -> Vec<Vec<usize>> { batches.iter().map(|one| one.blocks.clone()).collect() };
    let patches = |batches: &[PatchBatch]| -> Vec<usize> { batches.iter().map(|one| one.patches).collect() };
    assert_eq!(blocks(&off), [vec![6, 2, 3], vec![1, 4, 12], vec![5]]);
    assert_eq!(patches(&off), [24, 48, 20]);
    assert_eq!(blocks(&on), [vec![6, 2], vec![3, 1], vec![4, 12], vec![5]]);
    assert_eq!(patches(&on), [256; 4]);
}

#[test]
fn a_reading_model_on_the_ladder_writes_what_it_writes_off_it_and_passes_its_check() -> Tested {
    let bench = bench()?;
    let (shots, runtime) = (shots(), shared()?);
    let on = |batching| RegionReader::of(runtime, &bench.package, Device::Cpu, batching);
    let wanted = on(ReaderBatching { shapes: Shapes::Exact, ..SPLIT })?.bounded(9).words(&asked(&shots))?;
    assert!(wanted.iter().any(|words| words.len() > 4), "{wanted:?}");
    assert_eq!(on(SPLIT)?.bounded(9).words(&asked(&shots))?, wanted);
    let checked = on(SPLIT)?.checked(bench.package.reference());
    assert_eq!(checked.err().map(|fault| fault.to_string()), None);
    Ok(())
}

#[test]
fn a_describing_model_on_the_ladder_writes_what_it_writes_off_it_and_passes_its_check() -> Tested {
    let bench = describer_bench()?;
    let (shots, runtime) = (shots(), shared()?);
    let on = |batching| describing_reader(runtime, &bench.package, Device::Cpu, batching);
    let wanted = on(ReaderBatching { shapes: Shapes::Exact, ..SPLIT })?.bounded(9).words(&asked(&shots))?;
    assert!(wanted.iter().any(|words| words.len() > 4), "{wanted:?}");
    assert_eq!(on(SPLIT)?.bounded(9).words(&asked(&shots))?, wanted);
    let checked = on(SPLIT)?.checked(bench.package.reference());
    assert_eq!(checked.err().map(|fault| fault.to_string()), None);
    Ok(())
}

#[test]
fn three_prompts_are_read_in_one_part_off_the_ladder_and_in_two_that_are_stacked_on_it() -> Tested {
    let bench = bench()?;
    let sound = processor_files(&bench.single);
    let stackless = ReaderFiles { stack: sound.fold, ..sound };
    let shots: Vec<Shot> = shots().into_iter().take(3).collect();
    let off = ReaderBatching { shapes: Shapes::Exact, ..SPLIT };
    let wanted = reader_on(&sound, off)?.words(&asked(&shots))?;
    assert_eq!(reader_on(&stackless, off)?.words(&asked(&shots))?, wanted);
    assert_eq!(reader_on(&sound, SPLIT)?.words(&asked(&shots))?, wanted);
    let said = reader_on(&stackless, SPLIT)?.words(&asked(&shots)).err().map(|fault| fault.to_string());
    assert!(said.as_ref().is_some_and(|said| said.contains("fk0")), "{said:?}");
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RunSeen {
    width: usize,
    ink: usize,
    widths: Vec<i64>,
}

type RunsSeen = Arc<Mutex<Vec<RunSeen>>>;

struct Watched {
    networks: Lining,
    runs: RunsSeen,
}

impl LineNetworks for Watched {
    fn spots(&mut self, sheet: &PictureFed<'_>) -> Result<SpotsFound, Breakdown> {
        self.networks.spots(sheet)
    }

    fn frames(&mut self, strips: &PictureFed<'_>, widths: &[i64], classes: usize) -> Result<FramesRead, Breakdown> {
        let seen = RunSeen { width: strips.width, ink: strips.ink.len(), widths: widths.to_vec() };
        locked(&self.runs).push(seen);
        self.networks.frames(strips, widths, classes)
    }
}

struct PageSeen {
    text: String,
    runs: Vec<RunSeen>,
}

fn page_read(bench: &LinesBench, shapes: Shapes) -> Result<PageSeen, Box<dyn std::error::Error>> {
    let runs = RunsSeen::default();
    let networks = Lining::open(shared()?, &bench.package.pieces(), ReaderRoute::Processor)?;
    let watched = Watched { networks, runs: Arc::clone(&runs) };
    let mut reader = LinesReader::over(Box::new(watched), &bench.package, 1, shapes);
    let texts = ["cab", "dab a-b cab d bad", "bad cab"];
    let put = |(line, text): (usize, &'static str)| LinePut {
        text,
        left: 60,
        top: line.saturating_mul(60).saturating_add(100),
    };
    let drawn: Vec<LinePut<'_>> = texts.into_iter().enumerate().map(put).collect();
    let pixels = lined_page(640, 768, &drawn);
    let read = reader.page(&Raster { height: 640, width: 768, pixels: &pixels })?.placed(&[]);
    let text = read.into_iter().map(|region| region.text).collect::<Vec<_>>().join("|");
    let runs = locked(&runs).clone();
    Ok(PageSeen { text, runs })
}

#[test]
fn the_lines_of_a_page_on_the_ladder_run_in_whole_steps_and_read_as_they_do_off_it() -> Tested {
    let bench = lines_bench()?;
    let (exact, laddered) = (page_read(&bench, Shapes::Exact)?, page_read(&bench, Shapes::Laddered)?);
    assert_eq!((exact.text.lines().count(), &laddered.text), (3, &exact.text));
    let ([off], [on]) = (exact.runs.as_slice(), laddered.runs.as_slice()) else {
        return Err("not one run each".into());
    };
    assert_eq!((off.widths.len(), on.widths.len()), (3, 4));
    assert_eq!(on.width, off.width.next_multiple_of(128));
    assert_ne!(on.width, off.width);
    assert_eq!((on.widths.get(..3), on.widths.last()), (Some(off.widths.as_slice()), Some(&i64::try_from(on.width)?)));
    assert_eq!([off.ink, on.ink], [3 * 64 * off.width, 4 * 64 * on.width]);
    Ok(())
}

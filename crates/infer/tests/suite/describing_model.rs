use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::describer::{DescriptionRead, PictureDescriber};
use sift_infer::describing::{DescriberPrompt, laid_by_row};
use sift_infer::fitting::edged;
use sift_infer::patches::{PatchBatch, PatchGrid, Patched, Raster};
use sift_infer::rounding::Shapes;
use sift_infer::session::Breakdown;
use sift_infer::session::opening::ReaderRoute;
use sift_infer::session::viewing::Viewing;
use sift_model::describing_package::DescribingPackage;
use sift_model::package::{Device, Trust};
use sift_model::tokens::Tokens;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::recited::{PromptToken, TokenSight, next_share, recited};
use sift_testkit::seeded::Seeded;
use sift_testkit::sighted::PictureGiven;
use sift_testkit::tiny_describer::{
    TOWER_MERGE, TOWER_PATCH, describer_tokenizer, published_describer, published_loud_describer,
};
use sift_testkit::tiny_reader::TinyReader;
use sift_testkit::towered::towered;

use crate::Tested;

const GRID: PatchGrid = PatchGrid { patch: TOWER_PATCH, merge: TOWER_MERGE, side: 0 };
const BLOCK: usize = TOWER_PATCH * TOWER_MERGE;
const NEAR: f32 = 2.0e-4;
const NEAR_IN_HALF: f32 = 4.0e-2;
const SHARE_NEAR: f32 = 1.0e-5;
const SHARE_NEAR_IN_HALF: f32 = 2.0e-3;
const PICTURE_ID: u32 = 4;
const ROW_ID: u32 = 5;
const LAST_ROW_ID: u32 = 6;
const OPENING: [u32; 5] = [2, 7, 3, 2, 8];
const CLOSING: [u32; 4] = [10, 3, 2, 9];
const ANSWER_ENDS: [i64; 2] = [1, 3];
const MOST: usize = 40;

type Publishing = fn(&Path) -> Result<TinyReader, Box<dyn std::error::Error>>;

pub(crate) struct DescriberBench {
    pub(crate) model: TinyReader,
    pub(crate) package: DescribingPackage,
    kept: tempfile::TempDir,
}

struct Shown {
    rows: usize,
    columns: usize,
    pixels: Vec<u8>,
}

impl DescriberBench {
    pub(crate) fn folder(&self) -> std::path::PathBuf {
        self.kept.path().join("packed").join(self.package.name().to_string())
    }
}

pub(crate) fn describer_bench() -> Result<DescriberBench, Box<dyn std::error::Error>> {
    bench_of(published_describer)
}

fn bench_of(published: Publishing) -> Result<DescriberBench, Box<dyn std::error::Error>> {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    let model = published(&source)?;
    let packed = sift_infer::pack::pack(&source, &kept.path().join("packed"), 1, sift_testkit::runtime::shared()?)?;
    Ok(DescriberBench { model, package: opened_describer(&packed.path)?, kept })
}

pub(crate) fn opened_describer(folder: &Path) -> Result<DescribingPackage, Box<dyn std::error::Error>> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    Ok(DescribingPackage::open(&Disk::from(Arc::clone(&clock)), folder, Trust::Contents, deadline)?)
}

fn shown(seed: u64, rows: usize, columns: usize) -> Shown {
    let mut seeded = Seeded::new(seed);
    let dots = [rows, columns].map(|blocks| blocks.saturating_mul(BLOCK));
    let pixels = (0..dots[0].saturating_mul(dots[1]).saturating_mul(3))
        .map(|_| u8::try_from(seeded.below(256)).unwrap_or(0))
        .collect();
    Shown { rows, columns, pixels }
}

impl Shown {
    const fn raster(&self) -> Raster<'_> {
        let (height, width) = (self.rows.saturating_mul(BLOCK), self.columns.saturating_mul(BLOCK));
        Raster { height, width, pixels: self.pixels.as_slice() }
    }

    fn reference(&self, model: &TinyReader) -> Vec<Vec<f32>> {
        let (rows, columns) = (self.rows.saturating_mul(TOWER_MERGE), self.columns.saturating_mul(TOWER_MERGE));
        towered(model, &PictureGiven { rows, columns, pixels: &self.pixels })
    }

    fn prompt(&self, model: &TinyReader) -> Vec<PromptToken> {
        let word = |id: u32| TokenSight::Word(id);
        let mut sights: Vec<TokenSight> = OPENING.map(word).to_vec();
        for (row, features) in self.reference(model).chunks(self.columns).enumerate() {
            sights.extend(features.iter().map(|one| TokenSight::Picture(one.clone())));
            sights.push(word(if row.saturating_add(1) == self.rows { LAST_ROW_ID } else { ROW_ID }));
        }
        sights.extend(CLOSING.map(word));
        sights.into_iter().zip(0..).map(|(sight, place)| PromptToken { sight, place: [place; 3] }).collect()
    }
}

fn seen(
    package: &DescribingPackage,
    device: Device,
    shots: &[Shown],
) -> Result<Vec<Vec<f32>>, Box<dyn std::error::Error>> {
    let cut: Vec<Patched> = shots.iter().filter_map(|shot| Patched::cut(&shot.raster(), GRID)).collect();
    let runtime = sift_testkit::runtime::shared()?;
    let mut viewing = Viewing::open(runtime, &package.files(device).sight, ReaderRoute::Processor)?;
    Ok(viewing.look(&PatchBatch::of(&cut, GRID, Shapes::Exact))?)
}

fn apart(one: &[f32], other: &[f32]) -> f32 {
    assert_eq!(one.len(), other.len());
    one.iter().zip(other).map(|(one, other)| (one - other).abs()).fold(0.0, f32::max)
}

#[test]
fn the_picture_side_of_a_packed_describer_sees_what_plain_arithmetic_sees_in_both_precisions() -> Tested {
    let bench = describer_bench()?;
    let shots = [shown(3, 2, 3), shown(4, 1, 1)];
    for (device, near) in [(Device::Cpu, NEAR), (Device::Gpu, NEAR_IN_HALF)] {
        let features = seen(&bench.package, device, &shots)?;
        for (shot, made) in shots.iter().zip(&features) {
            let distance = apart(made, &shot.reference(&bench.model).concat());
            assert!(distance < near, "{} by {} blocks lie {distance} apart on {device:?}", shot.rows, shot.columns);
        }
    }
    Ok(())
}

#[test]
fn a_picture_side_that_writes_beyond_16_bits_inside_sees_in_16_bits_what_the_reference_sees() -> Tested {
    let bench = bench_of(published_loud_describer)?;
    let shot = shown(3, 2, 3);
    let features = seen(&bench.package, Device::Gpu, std::slice::from_ref(&shot))?;
    let distance = apart(&features.concat(), &shot.reference(&bench.model).concat());
    assert!(distance < NEAR_IN_HALF, "the features lie {distance} apart");
    Ok(())
}

fn until_the_end(words: Vec<u32>) -> Vec<u32> {
    words.into_iter().take_while(|word| !ANSWER_ENDS.contains(&i64::from(*word))).collect()
}

#[test]
fn a_packed_describer_writes_of_a_picture_what_the_reference_writes_until_it_ends() -> Tested {
    let bench = describer_bench()?;
    let shots = [shown(3, 2, 3), shown(5, 1, 2), shown(6, 3, 1)];
    let written = |shot: &Shown| recited(&bench.model, &shot.prompt(&bench.model), MOST);
    let ended: Vec<Vec<u32>> = shots.iter().map(|shot| until_the_end(written(shot))).collect();
    assert_eq!(ended.iter().map(Vec::len).collect::<Vec<usize>>(), [13, 0, MOST]);
    for device in [Device::Cpu, Device::Gpu] {
        let mut describer = PictureDescriber::of(sift_testkit::runtime::shared()?, &bench.package, device)?;
        for (shot, words) in shots.iter().zip(&ended) {
            let read = describer.written(&shot.raster(), &ANSWER_ENDS, MOST)?;
            assert_eq!(&read.words, words, "{} by {} blocks on {device:?}", shot.rows, shot.columns);
            assert_eq!(read.sure.len(), words.len());
        }
    }
    Ok(())
}

#[test]
fn a_packed_describer_is_as_sure_of_its_first_word_as_the_reference_in_both_precisions() -> Tested {
    let bench = describer_bench()?;
    for (device, near) in [(Device::Cpu, SHARE_NEAR), (Device::Gpu, SHARE_NEAR_IN_HALF)] {
        let mut describer = PictureDescriber::of(sift_testkit::runtime::shared()?, &bench.package, device)?;
        for shot in [shown(3, 2, 3), shown(6, 3, 1)] {
            let read = describer.written(&shot.raster(), &[], 1)?;
            let wanted = next_share(&bench.model, &shot.prompt(&bench.model));
            let distance = apart(&read.sure, &[wanted]);
            assert!(distance < near, "{distance} from {wanted} on {device:?}");
        }
        assert_eq!(describer.written(&shown(3, 2, 3).raster(), &[], 0)?, DescriptionRead::default());
    }
    Ok(())
}

#[test]
fn the_second_half_of_a_describing_package_holds_its_weights_in_16_bits() -> Tested {
    let bench = describer_bench()?;
    for part in ["weights.safetensors", "sight/weights.safetensors"] {
        let size = |device: Device| -> Result<u64, Box<dyn std::error::Error>> {
            let decoder = bench.package.files(device).decoder;
            Ok(std::fs::metadata(decoder.with_file_name(part))?.len())
        };
        let (single, half) = (size(Device::Cpu)?, size(Device::Gpu)?);
        assert_eq!(single.saturating_mul(2).div_euclid(half), 3, "{part} holds {single} bytes and {half}");
    }
    Ok(())
}

#[test]
fn a_describer_asks_for_the_blocks_of_a_picture_row_by_row_and_says_where_each_row_ends() -> Tested {
    let tokens = Tokens::load(describer_tokenizer().as_bytes(), 64)?;
    let prompt = DescriberPrompt::of(&tokens)?;
    let row = prompt.row([2, 3]);
    let picture = [PICTURE_ID, PICTURE_ID, PICTURE_ID, ROW_ID, PICTURE_ID, PICTURE_ID, PICTURE_ID, LAST_ROW_ID];
    let wanted: Vec<i64> = OPENING.into_iter().chain(picture).chain(CLOSING).map(i64::from).collect();
    assert_eq!(row.ids, wanted);
    let pictured: Vec<i64> = wanted.iter().map(|id| i64::from(*id == i64::from(PICTURE_ID))).collect();
    assert_eq!((row.pictured, row.next), (pictured, 17));
    assert_eq!(row.places, (0..17).map(|place| [place; 3]).collect::<Vec<[i64; 3]>>());
    assert_eq!(laid_by_row(&[1.0, 2.0, 3.0, 4.0], 1, 2), [1.0, 2.0, 0.0, 0.0, 3.0, 4.0]);
    assert_eq!(laid_by_row(&[1.0, 2.0, 3.0, 4.0], 2, 2), [1.0, 2.0, 3.0, 4.0]);
    let blind = describer_tokenizer().replace("<|vision_pad|>", "<|other|>");
    let refused = DescriberPrompt::of(&Tokens::load(blind.as_bytes(), 64)?).err().map(|unfit| unfit.to_string());
    let lacking = "the model's tokenizer.json cannot be used: lacks the token `<|vision_pad|>`, which a describing \
                   model's prompt needs";
    assert_eq!(refused.as_deref(), Some(lacking));
    Ok(())
}

#[test]
fn a_picture_is_shrunk_to_the_longest_edge_and_filled_up_to_whole_blocks_and_never_enlarged() {
    let cases = [
        ([300, 500], [308, 504]),
        ([2200, 1700], [1540, 1204]),
        ([29, 28], [56, 28]),
        ([1541, 100], [1540, 112]),
        ([100, 3000], [56, 1540]),
        ([1, 1], [28, 28]),
        ([1540, 1540], [1540, 1540]),
    ];
    for ([height, width], wanted) in cases {
        assert_eq!(edged(height, width, 28, 1540), Some(wanted), "{height} by {width}");
    }
    assert_eq!([edged(0, 9, 28, 1540), edged(3200, 1, 28, 1540), edged(9, 9, 0, 1540)], [None; 3]);
}

#[test]
fn a_describer_that_reads_its_reference_otherwise_or_a_picture_without_a_size_is_refused() -> Tested {
    let bench = describer_bench()?;
    let runtime = sift_testkit::runtime::shared()?;
    let mut describer = PictureDescriber::of(runtime, &bench.package, Device::Cpu)?;
    let reference = bench.package.reference();
    assert_eq!((&describer.reread()?.words, reference.words.len()), (&reference.words, 52));
    let thin = describer.written(&Raster { height: 100, width: 1, pixels: &[9; 300] }, &[], MOST);
    assert!(matches!(thin, Err(Breakdown::Picture { width: 1, height: 100 })));
    let mut other = reference.clone();
    other.sure.iter_mut().for_each(|sure| *sure = 0.0);
    assert!(matches!(describer.checked(&other), Err(Breakdown::Misread { word: 0 })));
    Ok(())
}

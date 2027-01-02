use sift_infer::patches::{PatchBatch, PatchGrid, Patched, Raster};
use sift_infer::rounding::Shapes;
use sift_infer::session::opening::ReaderRoute;
use sift_infer::session::viewing::Viewing;
use sift_testkit::recited::{PromptToken, TokenSight, recited};
use sift_testkit::sighted::{PictureGiven, sighted};
use sift_testkit::tiny_reader::{SIGHT_MERGE, SIGHT_PATCH, SIGHT_SIDE};

use crate::Tested;
use crate::reading_decoder::{Bench, WORDS, bench, written};

const GRID: PatchGrid = PatchGrid { patch: SIGHT_PATCH, merge: SIGHT_MERGE, side: SIGHT_SIDE };
const NEAR: f32 = 1.0e-4;
const NEAR_IN_HALF: f32 = 2.0e-2;

struct Shot {
    rows: usize,
    columns: usize,
    pixels: Vec<u8>,
}

fn shot(rows: usize, columns: usize) -> Shot {
    let count = rows.saturating_mul(columns).saturating_mul(SIGHT_PATCH * SIGHT_PATCH * 3);
    let pixels = (0..count).map(|at| u8::try_from(at.saturating_mul(37).saturating_add(11) % 251).unwrap_or(0));
    Shot { rows, columns, pixels: pixels.collect() }
}

impl Shot {
    fn cut(&self) -> Option<Patched> {
        let (height, width) = (self.rows.saturating_mul(SIGHT_PATCH), self.columns.saturating_mul(SIGHT_PATCH));
        Patched::cut(&Raster { height, width, pixels: &self.pixels }, GRID)
    }

    fn reference(&self, bench: &Bench) -> Vec<f32> {
        let given = PictureGiven { rows: self.rows, columns: self.columns, pixels: &self.pixels };
        sighted(&bench.reader, &given).concat()
    }
}

fn apart(left: &[f32], right: &[f32]) -> f32 {
    if left.len() != right.len() {
        return f32::INFINITY;
    }
    left.iter().zip(right).map(|(one, other)| (one - other).abs()).fold(0.0, f32::max)
}

fn seen(graph: &std::path::Path, shots: &[Shot]) -> Result<Vec<Vec<f32>>, Box<dyn std::error::Error>> {
    let cut: Vec<Patched> = shots.iter().filter_map(Shot::cut).collect();
    let mut viewing = Viewing::open(sift_testkit::runtime::shared()?, graph, ReaderRoute::Processor)?;
    Ok(viewing.look(&PatchBatch::of(&cut, GRID, Shapes::Exact))?)
}

#[test]
fn a_picture_is_cut_block_by_block_and_each_patch_knows_where_it_lies() -> Tested {
    let pixels: Vec<u8> = (0_u8..96).collect();
    let cut = Patched::cut(&Raster { height: 4, width: 8, pixels: &pixels }, GRID).ok_or("the picture was not cut")?;
    assert_eq!([cut.rows, cut.columns, cut.count()], [2, 4, 8]);
    assert_eq!(cut.places, [0, 0, 0, 1, 1, 0, 1, 1, 0, 2, 0, 3, 1, 2, 1, 3]);
    let first: Vec<f32> = cut.values.iter().take(12).copied().collect();
    assert_eq!(first, [0.0, 3.0, 24.0, 27.0, 1.0, 4.0, 25.0, 28.0, 2.0, 5.0, 26.0, 29.0]);
    let last: Vec<f32> = cut.values.iter().skip(84).copied().collect();
    assert_eq!(last, [66.0, 69.0, 90.0, 93.0, 67.0, 70.0, 91.0, 94.0, 68.0, 71.0, 92.0, 95.0]);
    assert_eq!(cut.taps.get(..4), Some(&[0, 0, 3, 3][..]));
    assert_eq!(cut.shares.get(..4), Some(&[0.093_75, 0.656_25, 0.031_25, 0.218_75][..]));
    assert_eq!(cut.taps.get(28..), Some(&[5, 5, 8, 8][..]));
    assert_eq!(cut.shares.get(28..), Some(&[0.218_75, 0.031_25, 0.656_25, 0.093_75][..]));
    Ok(())
}

#[test]
fn a_picture_that_no_block_divides_or_that_lacks_pixels_is_not_cut() {
    let pixels = vec![0_u8; 96];
    let cut =
        |height: usize, width: usize, grid: PatchGrid| Patched::cut(&Raster { height, width, pixels: &pixels }, grid);
    assert_eq!(cut(4, 8, GRID).map(|cut| cut.count()), Some(8));
    assert_eq!(cut(2, 16, GRID), None);
    assert_eq!(cut(8, 8, GRID), None);
    assert_eq!(cut(0, 8, GRID), None);
    assert_eq!(cut(4, 8, PatchGrid { patch: 0, ..GRID }), None);
    assert_eq!(Patched::cut(&Raster { height: 4, width: 6, pixels: &pixels }, GRID), None);
}

#[test]
fn pictures_of_different_sizes_in_one_batch_are_seen_as_the_reference_sees_each() -> Tested {
    let bench = bench()?;
    let shots = [shot(4, 6), shot(2, 2)];
    let cut: Vec<Patched> = shots.iter().filter_map(Shot::cut).collect();
    let batch = PatchBatch::of(&cut, GRID, Shapes::Exact);
    assert_eq!((batch.patches, batch.blocks.clone()), (24, vec![6, 1]));
    assert_eq!(batch.real.iter().sum::<i64>(), 28);
    assert_eq!(batch.real.get(24..30), Some(&[1, 1, 1, 1, 0, 0][..]));
    let features = seen(&bench.single.sight, &shots)?;
    for (shot, made) in shots.iter().zip(&features) {
        let distance = apart(made, &shot.reference(&bench));
        assert!(distance < NEAR, "a picture of {} by {} patches lies {distance} apart", shot.rows, shot.columns);
    }
    Ok(())
}

fn prompt(features: &[f32]) -> Vec<PromptToken> {
    let word = |id: u32, place: u32| PromptToken { sight: TokenSight::Word(id), place: [place; 3] };
    let blocks = (0_u32..2).flat_map(|row| (0_u32..3).map(move |column| [1, row, column]));
    let (rows, _) = features.as_chunks::<{ sift_testkit::tiny_reader::READER_HIDDEN }>();
    let pictured =
        rows.iter().zip(blocks).map(|(row, place)| PromptToken { sight: TokenSight::Picture(row.to_vec()), place });
    std::iter::once(word(5, 0)).chain(pictured).chain(std::iter::once(word(9, 3))).collect()
}

#[test]
fn what_the_picture_side_sees_is_read_as_the_reference_reads_it() -> Tested {
    let bench = bench()?;
    let shots = [shot(4, 6)];
    let features = seen(&bench.single.sight, &shots)?.concat();
    let wanted = recited(&bench.reader, &prompt(&shots[0].reference(&bench)), WORDS);
    assert_eq!(written(&bench.single, &[prompt(&features)], 3)?, vec![wanted]);
    Ok(())
}

#[test]
fn the_half_precision_picture_side_sees_nearly_what_the_single_one_sees() -> Tested {
    let bench = bench()?;
    let shots = [shot(4, 6), shot(2, 4)];
    let (single, half) = (seen(&bench.single.sight, &shots)?, seen(&bench.half.sight, &shots)?);
    assert_eq!(single.iter().map(Vec::len).collect::<Vec<usize>>(), [192, 64]);
    let distance = apart(&single.concat(), &half.concat());
    assert!(distance < NEAR_IN_HALF, "the two lie {distance} apart");
    Ok(())
}

#[test]
fn a_reader_whose_position_grid_is_not_the_one_its_settings_give_is_not_packed() -> Tested {
    let kept = tempfile::tempdir()?;
    let source = kept.path().join("published");
    sift_testkit::tiny_reader::published(&source)?;
    let settings = std::fs::read_to_string(source.join("config.json"))?;
    std::fs::write(source.join("config.json"), settings.replace("\"image_size\": 6", "\"image_size\": 8"))?;
    let packed = sift_infer::pack::pack(&source, &kept.path().join("packed"), 1, sift_testkit::runtime::shared()?);
    let said = packed.err().map(|fault| fault.to_string());
    let wanted = "the model's config.json gives a position grid of 4 by 4, where the weights hold 9 positions: name a \
                  folder holding a whole model";
    assert_eq!(said.as_deref(), Some(wanted));
    Ok(())
}

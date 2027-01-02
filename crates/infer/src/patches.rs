use sift_core::num::at;
use sift_proto::page::Picture;

use crate::rounding::Shapes;

pub const TAPS_EACH: usize = 4;
pub const PLACE_AXES: usize = 2;
pub const RASTER_COLOURS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatchGrid {
    pub patch: usize,
    pub merge: usize,
    pub side: usize,
}

#[derive(Clone, Copy, Debug)]
pub struct Raster<'a> {
    pub height: usize,
    pub width: usize,
    pub pixels: &'a [u8],
}

#[must_use]
pub fn raster(picture: &Picture) -> Raster<'_> {
    Raster { height: at(picture.height()), width: at(picture.width()), pixels: picture.pixels() }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Patched {
    pub rows: usize,
    pub columns: usize,
    pub values: Vec<f32>,
    pub taps: Vec<i64>,
    pub shares: Vec<f32>,
    pub places: Vec<i64>,
}

struct AxisTaps {
    near: usize,
    far: usize,
    part: f32,
}

fn ratio(part: i64, of: i64) -> f32 {
    f32::from(u16::try_from(part).unwrap_or(u16::MAX)) / f32::from(u16::try_from(of).unwrap_or(u16::MAX))
}

fn axis_taps(index: usize, extent: usize, across: usize) -> AxisTaps {
    let (index, extent) = (i64::try_from(index).unwrap_or(0), i64::try_from(extent).unwrap_or(1));
    let across = i64::try_from(across).unwrap_or(1);
    let doubled = extent.saturating_mul(2).max(1);
    let over = index.saturating_mul(2).saturating_add(1).saturating_mul(across).saturating_sub(extent);
    let held = |tap: i64| usize::try_from(tap.clamp(0, across.saturating_sub(1))).unwrap_or(0);
    let whole = over.div_euclid(doubled);
    AxisTaps { near: held(whole), far: held(whole.saturating_add(1)), part: ratio(over.rem_euclid(doubled), doubled) }
}

impl Patched {
    #[must_use]
    pub fn cut(raster: &Raster<'_>, grid: PatchGrid) -> Option<Self> {
        let block = grid.patch.checked_mul(grid.merge).filter(|block| *block > 0)?;
        let whole = raster.height.checked_mul(raster.width)?.checked_mul(RASTER_COLOURS)?;
        let fits = raster.height.is_multiple_of(block) && raster.width.is_multiple_of(block);
        if !fits || whole == 0 || raster.pixels.len() != whole {
            return None;
        }
        let (rows, columns) = (raster.height.div_euclid(grid.patch), raster.width.div_euclid(grid.patch));
        let mut made = Self { rows, columns, ..Self::default() };
        for place in block_order(rows, columns, grid.merge) {
            made.take(raster, grid, place);
        }
        Some(made)
    }

    #[must_use]
    pub const fn count(&self) -> usize {
        self.rows.saturating_mul(self.columns)
    }

    fn take(&mut self, raster: &Raster<'_>, grid: PatchGrid, place: [usize; 2]) {
        let [row, column] = place;
        for colour in 0..RASTER_COLOURS {
            for down in 0..grid.patch {
                let line = row.saturating_mul(grid.patch).saturating_add(down);
                let start = line.saturating_mul(raster.width).saturating_add(column.saturating_mul(grid.patch));
                let dots = raster.pixels.iter().skip(start.saturating_mul(RASTER_COLOURS).saturating_add(colour));
                self.values.extend(dots.step_by(RASTER_COLOURS).take(grid.patch).map(|byte| f32::from(*byte)));
            }
        }
        self.places.extend([row, column].map(|number| i64::try_from(number).unwrap_or(0)));
        if grid.side == 0 {
            return;
        }
        let (down, along) = (axis_taps(row, self.rows, grid.side), axis_taps(column, self.columns, grid.side));
        for (line, line_share) in [(down.near, 1.0 - down.part), (down.far, down.part)] {
            for (dot, dot_share) in [(along.near, 1.0 - along.part), (along.far, along.part)] {
                let tap = line.saturating_mul(grid.side).saturating_add(dot);
                self.taps.push(i64::try_from(tap).unwrap_or(0));
                self.shares.push(line_share * dot_share);
            }
        }
    }
}

fn block_order(rows: usize, columns: usize, merge: usize) -> impl Iterator<Item = [usize; 2]> {
    let within = move |block: usize| (0..merge).map(move |step| block.saturating_mul(merge).saturating_add(step));
    let blocks = (0..rows.checked_div(merge).unwrap_or(0))
        .flat_map(move |down| (0..columns.checked_div(merge).unwrap_or(0)).map(move |along| [down, along]));
    blocks
        .flat_map(move |[down, along]| within(down).flat_map(move |row| within(along).map(move |column| [row, column])))
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PatchBatch {
    pub patches: usize,
    pub blocks: Vec<usize>,
    pub values: Vec<f32>,
    pub taps: Vec<i64>,
    pub shares: Vec<f32>,
    pub places: Vec<i64>,
    pub real: Vec<i64>,
}

fn pad<T: Clone + Default>(held: &mut Vec<T>, given: &[T], each: usize, most: usize) {
    held.extend_from_slice(given);
    let missing = most.saturating_mul(each).saturating_sub(given.len());
    held.extend(std::iter::repeat_n(T::default(), missing));
}

impl PatchBatch {
    #[must_use]
    pub fn of(pictures: &[Patched], grid: PatchGrid, shapes: Shapes) -> Self {
        let most = shapes.patches(pictures.iter().map(Patched::count).max().unwrap_or(0));
        let pixels = grid.patch.saturating_mul(grid.patch).saturating_mul(RASTER_COLOURS);
        let merged = grid.merge.saturating_mul(grid.merge).max(1);
        let taps = if grid.side == 0 { 0 } else { TAPS_EACH };
        let mut batch = Self { patches: most, ..Self::default() };
        for picture in pictures {
            batch.blocks.push(picture.count().div_euclid(merged));
            pad(&mut batch.values, &picture.values, pixels, most);
            pad(&mut batch.taps, &picture.taps, taps, most);
            pad(&mut batch.shares, &picture.shares, taps, most);
            pad(&mut batch.places, &picture.places, PLACE_AXES, most);
            pad(&mut batch.real, &vec![1; picture.count()], 1, most);
        }
        batch
    }
}

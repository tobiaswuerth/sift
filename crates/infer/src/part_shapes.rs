use sift_core::num::at;
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::reading_recipe::ReadingRecipe;

use crate::lines::sheet::{LONGEST_SHEET_SIDE, SHEET_LONG, SHEET_SHORT};
use crate::lines::strips::STRIP_HEIGHT;
use crate::reader_engines::{EnginePart, LINE_RUNG, ReaderBoxes};
use crate::session::Breakdown;
use crate::session::decoding::{DROPPED_INPUT, PADDING_OLD_INPUT};
use crate::session::lining::{PICTURE_INPUT, WIDTHS_INPUT};
use crate::session::provider::ShapeRange;
use crate::session::reseating::PADDING_FRESH_INPUT;
use crate::signals::{
    FRESH_SIDE, GATHERED_SIDE, GraphSignals, HELD_SIDE, OLD_SIDE, PATCHES_SIDE, RECENT_SIDE, ROWS_SIDE, ReaderDims,
    TOKENS_SIDE, decoder_signals, fold_signals, seat_signals, sight_signals, stack_signals, tower_signals,
};

const USUAL_HELD: u32 = 512;
const USUAL_PROMPT: u32 = 256;
const USUAL_PATCHES: u32 = 1024;
const LEAST_SHEET_SIDE: usize = 32;
const NARROWEST_STRIP: usize = 4;
const USUAL_STRIPS: u32 = 16;
const USUAL_STRIP_WIDTH: usize = 512;

#[derive(Clone, Copy)]
enum Corner {
    Least,
    Usual,
    Most,
}

fn cornered(corner: Corner, sizes: [u32; 3]) -> u32 {
    let [least, usual, most] = sizes;
    match corner {
        Corner::Least => least,
        Corner::Usual => usual.min(most),
        Corner::Most => most,
    }
}

struct PartBox {
    part: EnginePart,
    boxes: ReaderBoxes,
}

impl PartBox {
    fn rows(&self, corner: Corner) -> u32 {
        let most = match self.part {
            EnginePart::Sight => self.boxes.pictures,
            EnginePart::Prompt | EnginePart::Stack => self.boxes.prompt_rows,
            EnginePart::Step | EnginePart::Fold | EnginePart::Seat => self.boxes.rows,
        };
        cornered(corner, [1, most, most])
    }

    fn tokens(&self, corner: Corner) -> u32 {
        match self.part {
            EnginePart::Prompt | EnginePart::Stack | EnginePart::Seat => {
                cornered(corner, [1, USUAL_PROMPT, self.boxes.prompt])
            }
            EnginePart::Sight | EnginePart::Step | EnginePart::Fold => 1,
        }
    }

    fn old(&self, corner: Corner) -> u32 {
        match self.part {
            EnginePart::Step | EnginePart::Fold | EnginePart::Seat => {
                cornered(corner, [1, USUAL_HELD, self.boxes.held])
            }
            EnginePart::Sight | EnginePart::Prompt | EnginePart::Stack => 1,
        }
    }

    fn refill_side(&self, name: &str, corner: Corner) -> Option<u32> {
        let boxes = &self.boxes;
        let sizes = match name {
            FRESH_SIDE => [1, boxes.prompt_rows, boxes.rows],
            PADDING_OLD_INPUT => [1, 1, boxes.prompt],
            DROPPED_INPUT => [1, 1, boxes.held],
            PADDING_FRESH_INPUT => [1, self.old(corner).saturating_sub(self.tokens(corner)), boxes.held],
            _ => return None,
        };
        Some(cornered(corner, sizes))
    }

    fn side(&self, name: &str, corner: Corner) -> Option<u32> {
        let boxes = &self.boxes;
        match name {
            ROWS_SIDE => Some(self.rows(corner)),
            GATHERED_SIDE => Some(cornered(corner, [1, boxes.rows.div_euclid(2), boxes.rows])),
            PATCHES_SIDE => Some(cornered(corner, [boxes.block, USUAL_PATCHES, boxes.patches])),
            TOKENS_SIDE => Some(self.tokens(corner)),
            OLD_SIDE => Some(self.old(corner)),
            HELD_SIDE => Some(self.old(corner).saturating_add(self.tokens(corner))),
            RECENT_SIDE => Some(boxes.room),
            other => self.refill_side(other, corner),
        }
    }

    fn shapes(&self, inputs: &[ValueInfo], corner: Corner) -> Result<String, Breakdown> {
        let unknown = |name: &String, input: &ValueInfo| {
            Breakdown::Shape(format!("the side `{name}` of the input `{}` has no size", input.name))
        };
        let sized = |side: &Dimension, input: &ValueInfo| match side {
            Dimension::Fixed(size) => Ok(size.to_string()),
            Dimension::Named(name) => {
                self.side(name, corner).map(|size| size.to_string()).ok_or_else(|| unknown(name, input))
            }
        };
        let written = |input: &ValueInfo| {
            let sides: Vec<String> = input.shape.iter().map(|side| sized(side, input)).collect::<Result<_, _>>()?;
            Ok(format!("{}:{}", input.name, sides.join("x")))
        };
        Ok(inputs.iter().map(written).collect::<Result<Vec<String>, Breakdown>>()?.join(","))
    }
}

pub fn range_of(inputs: &[ValueInfo], part: EnginePart, boxes: ReaderBoxes) -> Result<ShapeRange, Breakdown> {
    let sized = PartBox { part, boxes };
    let cornered = |corner| sized.shapes(inputs, corner);
    Ok(ShapeRange { least: cornered(Corner::Least)?, usual: cornered(Corner::Usual)?, most: cornered(Corner::Most)? })
}

#[derive(Clone, Copy)]
pub(crate) enum PictureSide {
    Tapped,
    Towered,
}

pub struct ReaderGraphs {
    dims: ReaderDims,
    patch: usize,
    side: PictureSide,
}

impl ReaderGraphs {
    fn of(sizes: [u32; 5], side: PictureSide) -> Self {
        let [layers, hidden, kv_heads, head_dim, patch] = sizes.map(at);
        Self { dims: ReaderDims { layers, hidden, kv_heads, head_dim }, patch, side }
    }

    #[must_use]
    pub fn reading(recipe: &ReadingRecipe) -> Self {
        let sizes = [recipe.layers, recipe.hidden, recipe.kv_heads, recipe.head_dim, recipe.patch];
        Self::of(sizes, PictureSide::Tapped)
    }

    #[must_use]
    pub fn describing(recipe: &DescribingRecipe) -> Self {
        let sizes = [recipe.layers, recipe.hidden, recipe.kv_heads, recipe.head_dim, recipe.patch];
        Self::of(sizes, PictureSide::Towered)
    }

    pub(crate) fn signals(&self, part: EnginePart) -> GraphSignals {
        let Self { dims, patch, side } = *self;
        match part {
            EnginePart::Sight => match side {
                PictureSide::Tapped => sight_signals(patch, dims.hidden),
                PictureSide::Towered => tower_signals(patch, dims.hidden),
            },
            EnginePart::Prompt | EnginePart::Step => decoder_signals(dims, Element::Float16),
            EnginePart::Fold => fold_signals(dims, Element::Float16),
            EnginePart::Stack => stack_signals(dims, Element::Float16),
            EnginePart::Seat => seat_signals(dims, Element::Float16),
        }
    }

    pub fn range(&self, part: EnginePart, boxes: ReaderBoxes) -> Result<ShapeRange, Breakdown> {
        range_of(&self.signals(part).inputs, part, boxes)
    }
}

#[must_use]
pub fn sheet_range() -> ShapeRange {
    let sheet = |height: usize, width: usize| format!("{PICTURE_INPUT}:1x1x{height}x{width}");
    ShapeRange {
        least: sheet(LEAST_SHEET_SIDE, LEAST_SHEET_SIDE),
        usual: sheet(SHEET_LONG, SHEET_SHORT),
        most: sheet(LONGEST_SHEET_SIDE, LONGEST_SHEET_SIDE),
    }
}

#[must_use]
pub fn strip_range() -> ShapeRange {
    let strips =
        |rows: u32, width: usize| format!("{PICTURE_INPUT}:{rows}x1x{STRIP_HEIGHT}x{width},{WIDTHS_INPUT}:{rows}");
    ShapeRange {
        least: strips(1, NARROWEST_STRIP),
        usual: strips(USUAL_STRIPS, USUAL_STRIP_WIDTH),
        most: strips(LINE_RUNG.rows, at(LINE_RUNG.tokens)),
    }
}

use std::path::Path;

use ort::value::TensorRef;

use crate::session::decoding::{GivenValues, one};
use crate::session::opening::{PartGraph, PartSession, ReaderRoute, opened};
use crate::session::vectors::sound;
use crate::session::{Breakdown, Runtime, fault};

pub(crate) const PIXELS_INPUT: &str = "pixels";
pub(crate) const LOGITS_OUTPUT: &str = "logits";
pub(crate) const BOXES_OUTPUT: &str = "pred_boxes";
pub(crate) const RELATIVE_OUTPUT: &str = "relative_order";
pub(crate) const SUCCESSOR_OUTPUT: &str = "successor_order";
pub(crate) const WARP_OUTPUT: &str = "warp";
pub const OUTLINE_COLOURS: usize = 3;
pub const LAYOUT_PART: &str = "layout";
pub const LAYOUT_PAGES: u32 = 8;

pub struct PagesGiven<'a> {
    pub side: usize,
    pub pixels: &'a [f32],
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outlines {
    pub pages: usize,
    pub logits: Vec<f32>,
    pub boxes: Vec<f32>,
    pub relative: Vec<f32>,
    pub successor: Vec<f32>,
    pub warp: Vec<f32>,
}

pub struct Outlining {
    graph: PartSession,
}

impl Outlining {
    pub fn open(runtime: &Runtime, graph: &Path, route: ReaderRoute<'_>) -> Result<Self, Breakdown> {
        Ok(Self { graph: opened(runtime, PartGraph { part: LAYOUT_PART, graph }, route)? })
    }

    pub fn outline(&mut self, given: &PagesGiven<'_>) -> Result<Outlines, Breakdown> {
        let area = given.side.saturating_mul(given.side).saturating_mul(OUTLINE_COLOURS);
        let pages = given.pixels.len().checked_div(area).unwrap_or(0);
        if given.pixels.is_empty() {
            return Ok(Outlines::default());
        }
        let mut fed = GivenValues::default();
        let sides = [pages, OUTLINE_COLOURS, given.side, given.side];
        fed.give(PIXELS_INPUT, TensorRef::from_array_view((sides, given.pixels)).map_err(fault)?);
        let mut outputs = fed.run(&mut self.graph)?;
        let mut read = |name: &str| -> Result<Vec<f32>, Breakdown> {
            sound(one(&mut outputs, name)?.try_extract_tensor::<f32>().map_err(fault)?.1)
        };
        Ok(Outlines {
            pages,
            logits: read(LOGITS_OUTPUT)?,
            boxes: read(BOXES_OUTPUT)?,
            relative: read(RELATIVE_OUTPUT)?,
            successor: read(SUCCESSOR_OUTPUT)?,
            warp: read(WARP_OUTPUT)?,
        })
    }
}

use ort::value::TensorRef;
use sift_model::lines_package::LinesPieces;

use crate::session::decoding::{CHOSEN_OUTPUT, GivenValues, SURE_OUTPUT, one};
use crate::session::opening::{PartGraph, PartSession, ReaderRoute, opened};
use crate::session::vectors::sound;
use crate::session::{Breakdown, Runtime, fault};

pub(crate) const PICTURE_INPUT: &str = "x";
pub(crate) const WIDTHS_INPUT: &str = "w";
pub(crate) const SPOTS_OUTPUT: &str = "seg";
pub(crate) const REACH_OUTPUT: &str = "dist";
pub(crate) const DETECTOR_PART: &str = "detector";
pub(crate) const RECOGNISER_PART: &str = "recogniser";
const GREY: usize = 1;
const UNCHOOSING: &str = "the recogniser does not choose its letters, as one that this version packs does: pack the \
                          line model anew";

pub struct PictureFed<'a> {
    pub height: usize,
    pub width: usize,
    pub ink: &'a [f32],
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpotsFound {
    pub seg: Vec<f32>,
    pub dist: Vec<f32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FramesRead {
    pub frames: usize,
    pub classes: Vec<i64>,
    pub sure: Vec<f32>,
}

pub trait LineNetworks: Send {
    fn spots(&mut self, sheet: &PictureFed<'_>) -> Result<SpotsFound, Breakdown>;

    fn frames(&mut self, strips: &PictureFed<'_>, widths: &[i64], classes: usize) -> Result<FramesRead, Breakdown>;
}

pub struct Lining {
    detector: PartSession,
    recogniser: PartSession,
}

fn rows(fed: &PictureFed<'_>) -> usize {
    fed.ink.len().checked_div(fed.height.saturating_mul(fed.width)).unwrap_or(0)
}

impl Lining {
    pub fn open(runtime: &Runtime, pieces: &LinesPieces, route: ReaderRoute<'_>) -> Result<Self, Breakdown> {
        let held = |part: &'static str, graph| opened(runtime, PartGraph { part, graph }, route);
        let detector = held(DETECTOR_PART, &pieces.detector)?;
        Ok(Self { detector, recogniser: held(RECOGNISER_PART, &pieces.recogniser)? })
    }
}

impl LineNetworks for Lining {
    fn spots(&mut self, sheet: &PictureFed<'_>) -> Result<SpotsFound, Breakdown> {
        let mut fed = GivenValues::default();
        let sides = [rows(sheet), GREY, sheet.height, sheet.width];
        fed.give(PICTURE_INPUT, TensorRef::from_array_view((sides, sheet.ink)).map_err(fault)?);
        let mut outputs = fed.run(&mut self.detector)?;
        let mut read = |name: &str| -> Result<Vec<f32>, Breakdown> {
            sound(one(&mut outputs, name)?.try_extract_tensor::<f32>().map_err(fault)?.1)
        };
        Ok(SpotsFound { seg: read(SPOTS_OUTPUT)?, dist: read(REACH_OUTPUT)? })
    }

    fn frames(&mut self, strips: &PictureFed<'_>, widths: &[i64], classes: usize) -> Result<FramesRead, Breakdown> {
        let mut fed = GivenValues::default();
        let sides = [widths.len(), GREY, strips.height, strips.width];
        fed.give(PICTURE_INPUT, TensorRef::from_array_view((sides, strips.ink)).map_err(fault)?);
        fed.give(WIDTHS_INPUT, TensorRef::from_array_view(([widths.len()], widths)).map_err(fault)?);
        let mut outputs = fed.run(&mut self.recogniser)?;
        if !outputs.contains_key(CHOSEN_OUTPUT) {
            return Err(Breakdown::Shape(UNCHOOSING.to_owned()));
        }
        let chosen = one(&mut outputs, CHOSEN_OUTPUT)?.try_extract_tensor::<i64>().map_err(fault)?.1.to_vec();
        let sure = sound(one(&mut outputs, SURE_OUTPUT)?.try_extract_tensor::<f32>().map_err(fault)?.1)?;
        let known = 0..i64::try_from(classes).unwrap_or(i64::MAX);
        if let Some(beyond) = chosen.iter().find(|class| !known.contains(class)) {
            let what = format!("the recogniser chose the class {beyond}, where its package names {classes}");
            return Err(Breakdown::Shape(what));
        }
        Ok(FramesRead { frames: chosen.len().checked_div(widths.len()).unwrap_or(0), classes: chosen, sure })
    }
}

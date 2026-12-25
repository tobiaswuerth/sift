use ort::session::Session as Inner;
use ort::value::TensorRef;
use sift_model::lines_package::LinesPieces;

use crate::session::decoding::{GivenValues, ReaderRoute, one, opened};
use crate::session::{Breakdown, Runtime, fault};

pub(crate) const PICTURE_INPUT: &str = "x";
pub(crate) const WIDTHS_INPUT: &str = "w";
pub(crate) const SPOTS_OUTPUT: &str = "seg";
pub(crate) const REACH_OUTPUT: &str = "dist";
pub(crate) const LETTERS_OUTPUT: &str = "lg";
const GREY: usize = 1;
const NEGLIGIBLE: f32 = 25.0;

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

pub struct Lining {
    detector: Inner,
    recogniser: Inner,
}

struct Surest {
    class: i64,
    sure: f32,
}

fn surest(logits: &[f32]) -> Surest {
    let (mut class, mut most) = (0_i64, f32::MIN);
    for (place, logit) in (0_i64..).zip(logits) {
        if *logit > most {
            (class, most) = (place, *logit);
        }
    }
    let near = logits.iter().filter(|logit| **logit > most - NEGLIGIBLE);
    let total: f32 = near.map(|logit| (logit - most).exp()).sum();
    Surest { class, sure: total.recip() }
}

fn rows(fed: &PictureFed<'_>) -> usize {
    fed.ink.len().checked_div(fed.height.saturating_mul(fed.width)).unwrap_or(0)
}

impl Lining {
    pub fn open(runtime: &Runtime, pieces: &LinesPieces, route: ReaderRoute) -> Result<Self, Breakdown> {
        let detector = opened(runtime, &pieces.detector, route)?;
        Ok(Self { detector, recogniser: opened(runtime, &pieces.recogniser, route)? })
    }

    pub fn spots(&mut self, sheet: &PictureFed<'_>) -> Result<SpotsFound, Breakdown> {
        let mut fed = GivenValues::default();
        let sides = [rows(sheet), GREY, sheet.height, sheet.width];
        fed.give(PICTURE_INPUT, TensorRef::from_array_view((sides, sheet.ink)).map_err(fault)?);
        let mut outputs = fed.run(&mut self.detector)?;
        let mut read = |name: &str| -> Result<Vec<f32>, Breakdown> {
            Ok(one(&mut outputs, name)?.try_extract_tensor::<f32>().map_err(fault)?.1.to_vec())
        };
        Ok(SpotsFound { seg: read(SPOTS_OUTPUT)?, dist: read(REACH_OUTPUT)? })
    }

    pub fn frames(&mut self, strips: &PictureFed<'_>, widths: &[i64], classes: usize) -> Result<FramesRead, Breakdown> {
        let mut fed = GivenValues::default();
        let sides = [widths.len(), GREY, strips.height, strips.width];
        fed.give(PICTURE_INPUT, TensorRef::from_array_view((sides, strips.ink)).map_err(fault)?);
        fed.give(WIDTHS_INPUT, TensorRef::from_array_view(([widths.len()], widths)).map_err(fault)?);
        let mut outputs = fed.run(&mut self.recogniser)?;
        let letters = one(&mut outputs, LETTERS_OUTPUT)?;
        let (shape, logits) = letters.try_extract_tensor::<f32>().map_err(fault)?;
        let given = shape.last().map_or(0, |width| usize::try_from(*width).unwrap_or(0));
        if given != classes {
            let what = format!("the recogniser tells {given} classes apart, where its package names {classes}");
            return Err(Breakdown::Shape(what));
        }
        let read: Vec<Surest> = logits.chunks(classes.max(1)).map(surest).collect();
        Ok(FramesRead {
            frames: read.len().checked_div(widths.len()).unwrap_or(0),
            classes: read.iter().map(|frame| frame.class).collect(),
            sure: read.iter().map(|frame| frame.sure).collect(),
        })
    }
}

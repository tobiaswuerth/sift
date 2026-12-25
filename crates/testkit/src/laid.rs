use crate::laid::maps::FeatureMap;
use crate::tiny_layout::{PLAN_STEM, TinyLayout};

mod rows;
mod maps;
mod trunk;
mod picked;
mod refined;
mod tails;

const BYTE_PART: f32 = 1.0 / 255.0;

pub struct LaidOut {
    pub logits: Vec<f32>,
    pub boxes: Vec<f32>,
    pub relative: Vec<f32>,
    pub successor: Vec<f32>,
    pub warp: Vec<f32>,
}

#[must_use]
pub fn laid_out(model: &TinyLayout, picture: &[f32]) -> LaidOut {
    let colours = PLAN_STEM.first().copied().unwrap_or(0);
    let shares = picture.iter().map(|byte| byte * BYTE_PART).collect();
    let given = FeatureMap { channels: colours, side: model.side(), values: shares };
    let levels = trunk::pyramid(model, &given);
    let chosen = picked::chosen(model, &levels);
    let refined = refined::refined(model, &chosen);
    let ordered = tails::ordered(model, &refined.content);
    let warp = levels.get(1).map_or_else(Vec::new, |level| tails::warped(model, level));
    LaidOut {
        logits: refined.logits.values,
        boxes: refined.boxes.values,
        relative: ordered.relative,
        successor: ordered.successor,
        warp,
    }
}

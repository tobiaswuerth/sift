use std::iter;

use crate::laid::maps::FeatureMap;
use crate::laid::rows::{TokenRows, real};
use crate::laid::trunk::{dense, projected, relu};
use crate::tiny_layout::{PLAN_BOX_NUMBERS, PLAN_HIDDEN, PLAN_QUERIES, TinyLayout};

const ANCHOR_SHARE: f32 = 0.05;
const ANCHOR_EDGE: f32 = 0.01;
const ANCHOR_FAR: f32 = 1.0e4;
const HEAD_DEPTH: usize = 3;

pub(crate) struct QueriesChosen {
    pub(crate) source: TokenRows,
    pub(crate) sides: Vec<usize>,
    pub(crate) content: TokenRows,
    pub(crate) boxes: TokenRows,
}

pub(crate) fn mlp(model: &TinyLayout, input: &TokenRows, key: &str, count: usize) -> TokenRows {
    let mut held = input.linear(&dense(model, &format!("{key}.layers.0")));
    for number in 1..count {
        held = held.fired(relu).linear(&dense(model, &format!("{key}.layers.{number}")));
    }
    held
}

fn anchor(side: usize, reach: f32, cell: usize) -> Vec<f32> {
    let centre = |place: usize| (real(place) + 0.5) / real(side);
    let (low, high) = (0.5 - reach, 0.5 + reach);
    let (column, row) = (cell.rem_euclid(side.max(1)), cell.div_euclid(side.max(1)));
    let numbers = [centre(column), centre(row), low, low, high, low, high, high, low, high];
    let inside = numbers.iter().all(|number| *number > ANCHOR_EDGE && *number < 1.0 - ANCHOR_EDGE);
    let logits = numbers.iter().map(|number| (number / (1.0 - number)).ln());
    if inside { logits.collect() } else { Vec::new() }
}

fn anchors(sides: &[usize]) -> Vec<Vec<f32>> {
    let reaches = iter::successors(Some(ANCHOR_SHARE / 2.0), |reach| Some(reach * 2.0));
    let level = |(side, reach): (usize, f32)| (0..side.saturating_mul(side)).map(move |cell| anchor(side, reach, cell));
    sides.iter().copied().zip(reaches).flat_map(level).collect()
}

fn best(scores: &[f32], count: usize) -> Vec<usize> {
    let mut order: Vec<usize> = (0..scores.len()).collect();
    let score = |place: &usize| scores.get(*place).copied().unwrap_or(f32::MIN);
    order.sort_by(|one, two| score(two).total_cmp(&score(one)));
    order.truncate(count);
    order
}

pub(crate) fn chosen(model: &TinyLayout, levels: &[FeatureMap]) -> QueriesChosen {
    let projections = projected(model, levels, "decoder_input_proj");
    let sides: Vec<usize> = projections.iter().map(|map| map.side).collect();
    let source =
        TokenRows { width: PLAN_HIDDEN, values: projections.iter().flat_map(|map| map.lined().values).collect() };
    let placed = anchors(&sides);
    let kept = source
        .rows()
        .zip(&placed)
        .flat_map(|(row, anchor)| row.iter().map(move |value| if anchor.is_empty() { 0.0 } else { *value }));
    let memory = TokenRows { width: source.width, values: kept.collect() };
    let held = memory.linear(&dense(model, "enc_output.0")).evened(&dense(model, "enc_output.1"));
    let classes = held.linear(&dense(model, "enc_score_head"));
    let offsets = mlp(model, &held, "enc_bbox_head", HEAD_DEPTH);
    let moved = offsets.rows().zip(&placed).flat_map(|(row, anchor)| {
        row.iter().enumerate().map(move |(place, value)| value + anchor.get(place).copied().unwrap_or(ANCHOR_FAR))
    });
    let boxes = TokenRows { width: PLAN_BOX_NUMBERS, values: moved.collect() };
    let scores: Vec<f32> = classes.rows().map(|row| row.iter().copied().fold(f32::MIN, f32::max)).collect();
    let picks = best(&scores, PLAN_QUERIES);
    QueriesChosen { content: held.taken(&picks), boxes: boxes.taken(&picks), source, sides }
}

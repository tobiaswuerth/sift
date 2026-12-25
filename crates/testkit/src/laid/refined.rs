use crate::laid::maps::{FeatureMap, squared};
use crate::laid::picked::{QueriesChosen, mlp};
use crate::laid::rows::{TokenRows, real};
use crate::laid::trunk::{dense, relu, self_attended};
use crate::recited::shared_out;
use crate::tiny_layout::{PLAN_HEADS, PLAN_HIDDEN, PLAN_LAYERS, PLAN_POINTS, TinyLayout};

const LEAST_ODDS: f32 = 1.0e-5;
const POSITION_LAYERS: usize = 2;
const BOX_LAYERS: usize = 3;

pub(crate) struct Refined {
    pub(crate) content: TokenRows,
    pub(crate) boxes: TokenRows,
    pub(crate) logits: TokenRows,
}

pub(crate) fn sigmoid(value: f32) -> f32 {
    1.0 / (1.0 + (-value).exp())
}

fn odds(share: f32) -> f32 {
    let within = share.clamp(0.0, 1.0);
    (within.max(LEAST_ODDS) / (1.0 - within).max(LEAST_ODDS)).ln()
}

struct BoxSpan {
    across: f32,
    down: f32,
    wide: f32,
    tall: f32,
}

fn span(shares: &[f32]) -> BoxSpan {
    let extent = |first: usize| {
        let corners = shares.iter().skip(first).step_by(2).copied();
        corners.clone().fold(f32::MIN, f32::max) - corners.fold(f32::MAX, f32::min)
    };
    let number = |place: usize| shares.get(place).copied().unwrap_or(0.0);
    BoxSpan { across: number(0), down: number(1), wide: extent(2), tall: extent(3) }
}

struct PointView<'a> {
    maps: &'a [FeatureMap],
    offsets: &'a [f32],
    weights: &'a [f32],
    span: BoxSpan,
}

fn looked(view: &PointView<'_>, head: usize) -> Vec<f32> {
    let each = PLAN_HIDDEN.checked_div(PLAN_HEADS).unwrap_or(0);
    let spread = view.maps.len().saturating_mul(PLAN_POINTS);
    let first = head.saturating_mul(spread);
    let own: Vec<f32> = view.weights.iter().skip(first).take(spread).copied().collect();
    let reach = 0.5 / real(PLAN_POINTS);
    let mut total = vec![0.0_f32; each];
    for (spot, share) in shared_out(&own).iter().enumerate() {
        let pair = first.saturating_add(spot).saturating_mul(2);
        let moved = |place: usize| view.offsets.get(pair.saturating_add(place)).copied().unwrap_or(0.0);
        let across = moved(0).mul_add(view.span.wide * reach, view.span.across);
        let down = moved(1).mul_add(view.span.tall * reach, view.span.down);
        let Some(map) = view.maps.get(spot.div_euclid(PLAN_POINTS)) else { continue };
        for (place, sum) in total.iter_mut().enumerate() {
            *sum += share * map.sampled(head.saturating_mul(each).saturating_add(place), across, down);
        }
    }
    total
}

struct PlacesAsked<'a> {
    placed: &'a TokenRows,
    shares: &'a TokenRows,
}

fn gathered(model: &TinyLayout, key: &str, asked: &PlacesAsked<'_>, chosen: &QueriesChosen) -> TokenRows {
    let values = chosen.source.linear(&dense(model, &format!("{key}.value_proj")));
    let mut first = 0_usize;
    let mut maps = Vec::with_capacity(chosen.sides.len());
    for side in &chosen.sides {
        maps.push(squared(&values, first, *side));
        first = first.saturating_add(side.saturating_mul(*side));
    }
    let offsets = asked.placed.linear(&dense(model, &format!("{key}.sampling_offsets")));
    let weights = asked.placed.linear(&dense(model, &format!("{key}.attention_weights")));
    let queries = offsets.rows().zip(weights.rows()).zip(asked.shares.rows());
    let mixed = queries.flat_map(|((moves, shares), numbers)| {
        let view = PointView { maps: &maps, offsets: moves, weights: shares, span: span(numbers) };
        (0..PLAN_HEADS).flat_map(|head| looked(&view, head)).collect::<Vec<f32>>()
    });
    let rows = TokenRows { width: PLAN_HIDDEN, values: mixed.collect() };
    rows.linear(&dense(model, &format!("{key}.output_proj")))
}

struct QueryState {
    content: TokenRows,
    shares: TokenRows,
}

fn layer(model: &TinyLayout, held: &QueryState, number: usize, chosen: &QueriesChosen) -> QueryState {
    let key = format!("decoder.layers.{number}");
    let part = |name: &str| dense(model, &format!("{key}.{name}"));
    let position = mlp(model, &held.shares, "decoder.query_pos_head", POSITION_LAYERS);
    let asking = held.content.plus(&position);
    let mixed = self_attended(model, [&held.content, &asking], &format!("{key}.self_attn"));
    let first = held.content.plus(&mixed).evened(&part("self_attn_layer_norm"));
    let asked = PlacesAsked { placed: &first.plus(&position), shares: &held.shares };
    let seen = gathered(model, &format!("{key}.encoder_attn"), &asked, chosen);
    let second = first.plus(&seen).evened(&part("encoder_attn_layer_norm"));
    let fed = second.linear(&part("fc1")).fired(relu).linear(&part("fc2"));
    let content = second.plus(&fed).evened(&part("final_layer_norm"));
    let moved = mlp(model, &content, &format!("decoder.bbox_embed.{number}"), BOX_LAYERS);
    let stepped = moved.values.iter().zip(&held.shares.values).map(|(step, share)| sigmoid(step + odds(*share)));
    QueryState { shares: TokenRows { width: moved.width, values: stepped.collect() }, content }
}

pub(crate) fn refined(model: &TinyLayout, chosen: &QueriesChosen) -> Refined {
    let mut held = QueryState { content: chosen.content.clone(), shares: chosen.boxes.fired(sigmoid) };
    for number in 0..PLAN_LAYERS {
        held = layer(model, &held, number, chosen);
    }
    let last = PLAN_LAYERS.saturating_sub(1);
    let logits = held.content.linear(&dense(model, &format!("decoder.class_embed.{last}")));
    Refined { content: held.content, boxes: held.shares, logits }
}

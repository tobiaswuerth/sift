use sift_model::published_layout::{BOX_NUMBERS, LayoutShape};

use crate::pack::PackFault;
use crate::pack::graph::{Builder, integer};
use crate::pack::layout::net::{Heads, biased, evened, mlp, self_attended};
use crate::pack::layout::queries::QueriesPicked;
use crate::pack::ops::{
    binary, concat_values, gathered, integers, reduce_sum, reshaped, scalar_f32, scalar_i64, shared_out, sliced_last,
    transposed, unary, unsqueeze, vector_i64,
};

const DECODING: &str = "decoder";
const POSITION_DEPTH: usize = 2;
const BOX_DEPTH: usize = 3;
const POINT_NUMBERS: usize = 2;
const LEAST_ODDS_SHARE: f32 = 1.0e-5;

pub(crate) struct LayoutDecoded {
    pub(crate) content: String,
    pub(crate) boxes: String,
    pub(crate) logits: String,
}

fn whole(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn real(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn unshared(builder: &mut Builder, shares: &str) -> Result<String, PackFault> {
    let (none, all) = (scalar_f32(builder, "none", 0.0)?, scalar_f32(builder, "all", 1.0)?);
    let least = scalar_f32(builder, "least_share", LEAST_ODDS_SHARE)?;
    let within = builder.operator("Clip", &[shares, &none, &all], Vec::new());
    let rest = binary(builder, "Sub", &all, &within);
    let (above, below) = (binary(builder, "Max", &within, &least), binary(builder, "Max", &rest, &least));
    let odds = binary(builder, "Div", &above, &below);
    Ok(unary(builder, "Log", &odds))
}

fn enclosed(builder: &mut Builder, boxes: &str) -> String {
    let centre = sliced_last(builder, boxes, 0, 2);
    let corners = sliced_last(builder, boxes, 2, whole(BOX_NUMBERS));
    let paired = vector_i64(builder, "corners", &[0, 0, -1, 2]);
    let corners = reshaped(builder, &corners, &paired);
    let span = |graph: &mut Builder, operator: &str| {
        graph.operator(operator, &[&corners], vec![integers("axes", vec![2]), integer("keepdims", 0)])
    };
    let (most, least) = (span(builder, "ReduceMax"), span(builder, "ReduceMin"));
    let extent = binary(builder, "Sub", &most, &least);
    concat_values(builder, &[centre, extent], 2)
}

fn levelled(builder: &mut Builder, source: &str, key: &str, shape: &LayoutShape) -> Result<Vec<String>, PackFault> {
    let projected = biased(builder, source, &format!("{key}.value_proj"))?;
    let turned = transposed(builder, &projected, &[0, 2, 1]);
    let each = shape.hidden.checked_div(shape.heads).unwrap_or(0);
    let mut first = 0_usize;
    let mut levels = Vec::with_capacity(shape.strides.len());
    for stride in &shape.strides {
        let side = shape.side.checked_div(*stride).unwrap_or(0);
        let end = first.saturating_add(side.saturating_mul(side));
        let cut = sliced_last(builder, &turned, whole(first), whole(end));
        let square = vector_i64(builder, "square", &[-1, whole(each), whole(side), whole(side)]);
        levels.push(reshaped(builder, &cut, &square));
        first = end;
    }
    Ok(levels)
}

struct Looking<'a> {
    shape: &'a LayoutShape,
    key: &'a str,
    placed: &'a str,
    rect: &'a str,
}

fn grids(builder: &mut Builder, looking: &Looking<'_>) -> Result<String, PackFault> {
    let shape = looking.shape;
    let (heads, levels, points) = (whole(shape.heads), whole(shape.strides.len()), whole(shape.points));
    let offsets = biased(builder, looking.placed, &format!("{}.sampling_offsets", looking.key))?;
    let split = vector_i64(builder, "offsets", &[0, 0, heads, levels, points, whole(POINT_NUMBERS)]);
    let offsets = reshaped(builder, &offsets, &split);
    let centre = sliced_last(builder, looking.rect, 0, 2);
    let extent = sliced_last(builder, looking.rect, 2, 4);
    let portion = scalar_f32(builder, "point_share", 0.5 / real(shape.points))?;
    let reach = binary(builder, "Mul", &extent, &portion);
    let (centre, reach) = (unsqueeze(builder, &centre, &[2, 3, 4]), unsqueeze(builder, &reach, &[2, 3, 4]));
    let moved = binary(builder, "Mul", &offsets, &reach);
    let places = binary(builder, "Add", &centre, &moved);
    let (twice, one) = (scalar_f32(builder, "twice", 2.0)?, scalar_f32(builder, "one", 1.0)?);
    let doubled = binary(builder, "Mul", &places, &twice);
    let grid = binary(builder, "Sub", &doubled, &one);
    Ok(transposed(builder, &grid, &[0, 2, 3, 1, 4, 5]))
}

fn weights(builder: &mut Builder, looking: &Looking<'_>) -> Result<String, PackFault> {
    let shape = looking.shape;
    let made = biased(builder, looking.placed, &format!("{}.attention_weights", looking.key))?;
    let spread = whole(shape.strides.len().saturating_mul(shape.points));
    let headed = vector_i64(builder, "weights", &[0, 0, whole(shape.heads), spread]);
    let made = reshaped(builder, &made, &headed);
    let made = shared_out(builder, &made);
    let made = transposed(builder, &made, &[0, 2, 1, 3]);
    let beside = vector_i64(builder, "beside", &[-1, 1, whole(shape.queries), spread]);
    Ok(reshaped(builder, &made, &beside))
}

fn sampled(builder: &mut Builder, looking: &Looking<'_>, values: &[String]) -> Result<String, PackFault> {
    let shape = looking.shape;
    let (queries, points) = (whole(shape.queries), whole(shape.points));
    let grids = grids(builder, looking)?;
    let lined = vector_i64(builder, "grid", &[-1, queries, points, whole(POINT_NUMBERS)]);
    let mut seen = Vec::with_capacity(values.len());
    for (level, held) in values.iter().enumerate() {
        let pick = scalar_i64(builder, "level", whole(level));
        let own = gathered(builder, &grids, &pick, 2);
        let own = reshaped(builder, &own, &lined);
        seen.push(builder.operator("GridSample", &[held, &own], Vec::new()));
    }
    let seen = concat_values(builder, &seen, 3);
    let weights = weights(builder, looking)?;
    let weighed = binary(builder, "Mul", &seen, &weights);
    let summed = reduce_sum(builder, &weighed, &[-1], 0);
    let joined = vector_i64(builder, "joined", &[-1, whole(shape.hidden), queries]);
    let joined = reshaped(builder, &summed, &joined);
    let rows = transposed(builder, &joined, &[0, 2, 1]);
    biased(builder, &rows, &format!("{}.output_proj", looking.key))
}

struct QueryTurn {
    content: String,
    shares: String,
}

struct LayerFeed<'a> {
    shape: &'a LayoutShape,
    source: &'a str,
}

fn layer(
    builder: &mut Builder,
    held: &QueryTurn,
    number: usize,
    decoding: &LayerFeed<'_>,
) -> Result<QueryTurn, PackFault> {
    let shape = decoding.shape;
    let key = format!("{DECODING}.layers.{number}");
    let rect = enclosed(builder, &held.shares);
    let position = mlp(builder, &held.shares, &format!("{DECODING}.query_pos_head"), POSITION_DEPTH)?;
    let asking = binary(builder, "Add", &held.content, &position);
    let heads = Heads { count: shape.heads, hidden: shape.hidden };
    let mixed = self_attended(builder, [&held.content, &asking], &format!("{key}.self_attn"), heads)?;
    let after_self = binary(builder, "Add", &held.content, &mixed);
    let first = evened(builder, &after_self, &format!("{key}.self_attn_layer_norm"))?;
    let placed = binary(builder, "Add", &first, &position);
    let across = format!("{key}.encoder_attn");
    let values = levelled(builder, decoding.source, &across, shape)?;
    let seen = sampled(builder, &Looking { shape, key: &across, placed: &placed, rect: &rect }, &values)?;
    let after_seen = binary(builder, "Add", &first, &seen);
    let second = evened(builder, &after_seen, &format!("{key}.encoder_attn_layer_norm"))?;
    let widened = biased(builder, &second, &format!("{key}.fc1"))?;
    let active = unary(builder, "Relu", &widened);
    let narrowed = biased(builder, &active, &format!("{key}.fc2"))?;
    let after_fed = binary(builder, "Add", &second, &narrowed);
    let content = evened(builder, &after_fed, &format!("{key}.final_layer_norm"))?;
    let moved = mlp(builder, &content, &format!("{DECODING}.bbox_embed.{number}"), BOX_DEPTH)?;
    let before = unshared(builder, &held.shares)?;
    let after = binary(builder, "Add", &moved, &before);
    Ok(QueryTurn { shares: unary(builder, "Sigmoid", &after), content })
}

pub(crate) fn decoded(
    builder: &mut Builder,
    queried: &QueriesPicked,
    shape: &LayoutShape,
) -> Result<LayoutDecoded, PackFault> {
    let mut held = QueryTurn { content: queried.content.clone(), shares: unary(builder, "Sigmoid", &queried.boxes) };
    let decoding = LayerFeed { shape, source: &queried.source };
    for number in 0..shape.layers {
        held = layer(builder, &held, number, &decoding)?;
    }
    let last = shape.layers.saturating_sub(1);
    let logits = biased(builder, &held.content, &format!("{DECODING}.class_embed.{last}"))?;
    Ok(LayoutDecoded { content: held.content, boxes: held.shares, logits })
}

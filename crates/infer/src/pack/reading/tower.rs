use sift_model::published_describer::{DescriberShape, TowerShape};
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, Built, output_at};
use crate::pack::ops::{
    binary, cast_half, gelu_erf, linear, reshaped, rms_norm, silu, stream_eps, transposed, vector_i64, vector_wide,
    widened,
};
use crate::pack::precision::Precision;
use crate::pack::reading::GraphSignals;
use crate::pack::reading::attending::{LayerManner, LayerSizes, attended, whole};
use crate::pack::reading::sight::sight_signals;
use crate::pack::reading::turns::tower_turns;
use crate::patches::RASTER_COLOURS;
use crate::session::decoding::{FEATURES_INPUT, PATCHES_INPUT, PLACES_INPUT, SHARES_INPUT, TAPS_INPUT};

const PIXTRAL: &str = "model.vision_encoder";
const PROJECTION: &str = "model.vision_projection";
const WHOLE_BYTE: f32 = 255.0;

const TOWER_LAYER: LayerManner = LayerManner {
    layers: "model.vision_encoder.transformer.layers",
    before: "attention_norm",
    attention: "attention",
    spoken: "o_proj",
    after: "ffn_norm",
    project: applied,
    even: evened,
    feed: fed,
};

fn applied(builder: &mut Builder, input: &str, part: &str) -> Result<String, PackFault> {
    let weight = builder.weight_plain(&format!("{part}.weight"))?;
    Ok(linear(builder, input, &weight))
}

fn evened(builder: &mut Builder, input: &str, part: &str, eps: f32) -> Result<String, PackFault> {
    let weight = builder.weight_plain(&format!("{part}.weight"))?;
    Ok(rms_norm(builder, input, &weight, eps))
}

fn patches_embedded(builder: &mut Builder, shape: &TowerShape) -> Result<String, PackFault> {
    let dots = shape.patch.saturating_mul(shape.patch);
    let by_dot = |colours: [f32; RASTER_COLOURS]| -> Vec<f32> {
        colours.into_iter().flat_map(|colour| std::iter::repeat_n(colour, dots)).collect()
    };
    let shares = vector_wide(builder, "colour_shares", &by_dot(shape.spread.map(|one| (one * WHOLE_BYTE).recip())));
    let mut shift = shape.middle;
    shift.iter_mut().zip(shape.spread).for_each(|(middle, spread)| *middle /= -spread);
    let shift = vector_wide(builder, "colour_shift", &by_dot(shift));
    let scaled = binary(builder, "Mul", PATCHES_INPUT, &shares);
    let pixels = binary(builder, "Add", &scaled, &shift);
    let pixels = if builder.precision().is_half() { cast_half(builder, &pixels) } else { pixels };
    let weight = builder.weight_plain(&format!("{PIXTRAL}.patch_conv.weight"))?;
    let rows = vector_i64(builder, "patch_rows", &[whole(shape.hidden), -1]);
    let flat = reshaped(builder, &weight, &rows);
    let embedded = linear(builder, &pixels, &flat);
    evened(builder, &embedded, &format!("{PIXTRAL}.ln_pre"), shape.eps)
}

fn fed(builder: &mut Builder, after: &str, layer: &str) -> Result<String, PackFault> {
    let gate = applied(builder, after, &format!("{layer}.feed_forward.gate_proj"))?;
    let gated = silu(builder, &gate);
    let up = applied(builder, after, &format!("{layer}.feed_forward.up_proj"))?;
    let both = binary(builder, "Mul", &gated, &up);
    applied(builder, &both, &format!("{layer}.feed_forward.down_proj"))
}

fn projected(builder: &mut Builder, states: &str, shape: &DescriberShape) -> Result<String, PackFault> {
    let (merge, hidden) = (shape.tower.merge, shape.tower.hidden);
    let corners = merge.saturating_mul(merge);
    let eps = stream_eps(builder, shape.decoder.eps)?;
    let normed = evened(builder, states, &format!("{PROJECTION}.norm"), eps)?;
    let by_corner = vector_i64(builder, "by_corner", &[0, -1, whole(corners), whole(hidden)]);
    let blocks = reshaped(builder, &normed, &by_corner);
    let by_value = transposed(builder, &blocks, &[0, 1, 3, 2]);
    let by_block = vector_i64(builder, "by_block", &[0, 0, whole(hidden.saturating_mul(corners))]);
    let wide = reshaped(builder, &by_value, &by_block);
    let merged = applied(builder, &wide, &format!("{PROJECTION}.patch_merger.merging_layer"))?;
    let risen = applied(builder, &merged, &format!("{PROJECTION}.linear_1"))?;
    let risen = gelu_erf(builder, &risen);
    let fallen = applied(builder, &risen, &format!("{PROJECTION}.linear_2"))?;
    Ok(widened(builder, &fallen))
}

pub(crate) fn tower_signals(patch: usize, hidden: usize) -> GraphSignals {
    let mut signals = sight_signals(patch, hidden);
    signals.inputs.retain(|given| ![TAPS_INPUT, SHARES_INPUT].contains(&given.name.as_str()));
    signals
}

pub(crate) fn tower_written(shape: &DescriberShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let tower = &shape.tower;
    let layout = layout.narrowed(|name| name.starts_with(PIXTRAL) || name.starts_with(PROJECTION));
    let mut builder = Builder::new(layout, precision);
    let embedded = patches_embedded(&mut builder, tower)?;
    let turns = tower_turns(&mut builder, PLACES_INPUT, tower);
    let eps = stream_eps(&builder, tower.eps)?;
    let sizes = LayerSizes { layers: tower.layers, hidden: tower.hidden, heads: tower.heads, eps };
    let states = attended(&mut builder, embedded, &turns, &sizes, &TOWER_LAYER)?;
    let features = projected(&mut builder, &states, shape)?;
    output_at(&mut builder, &features, FEATURES_INPUT);
    let signals = tower_signals(tower.patch, shape.decoder.hidden);
    builder.finish(signals.inputs, signals.outputs)
}

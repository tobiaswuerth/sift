use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::published_reader::{ReaderShape, SightShape};
use sift_model::unfit::Unfit;
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, Built, output_at};
use crate::pack::ops::{
    binary, cast_half, gathered, gelu_erf, gelu_tanh, layer_norm, linear, reduce_sum, reshaped, scalar_wide, unsqueeze,
    vector_i64, widened,
};
use crate::pack::precision::Precision;
use crate::pack::reading::GraphSignals;
use crate::pack::reading::attending::{LayerManner, LayerSizes, attended, whole};
use crate::pack::reading::turns::sight_turns;
use crate::patches::{PLACE_AXES, RASTER_COLOURS, TAPS_EACH};
use crate::session::decoding::{FEATURES_INPUT, PATCHES_INPUT, PLACES_INPUT, REAL_INPUT, SHARES_INPUT, TAPS_INPUT};

const TOWER: &str = "visual.vision_model";
const PROJECTOR: &str = "mlp_AR";
const PROJECTOR_EPS: f32 = 1.0e-5;
const PIXEL_SHARE: f32 = 1.0 / 127.5;
const USED: [&str; 5] = [
    "visual.vision_model.embeddings.patch_embedding.",
    "visual.vision_model.embeddings.position_embedding.",
    "visual.vision_model.encoder.",
    "visual.vision_model.post_layernorm.",
    "mlp_AR.",
];

const SIGHT_LAYER: LayerManner = LayerManner {
    layers: "visual.vision_model.encoder.layers",
    before: "layer_norm1",
    attention: "self_attn",
    spoken: "out_proj",
    after: "layer_norm2",
    project: biased,
    even: evened,
    feed: fed,
};

fn biased(builder: &mut Builder, input: &str, part: &str) -> Result<String, PackFault> {
    let weight = builder.weight_plain(&format!("{part}.weight"))?;
    let bias = builder.weight_plain(&format!("{part}.bias"))?;
    let made = linear(builder, input, &weight);
    Ok(binary(builder, "Add", &made, &bias))
}

fn evened(builder: &mut Builder, input: &str, part: &str, eps: f32) -> Result<String, PackFault> {
    let weight = builder.weight_plain(&format!("{part}.weight"))?;
    let bias = builder.weight_plain(&format!("{part}.bias"))?;
    Ok(layer_norm(builder, input, &weight, &bias, eps))
}

fn patches_embedded(builder: &mut Builder, shape: &SightShape) -> Result<String, PackFault> {
    let unit = scalar_wide(builder, "pixel_share", PIXEL_SHARE);
    let scaled = binary(builder, "Mul", PATCHES_INPUT, &unit);
    let shift = scalar_wide(builder, "pixel_shift", -1.0);
    let pixels = binary(builder, "Add", &scaled, &shift);
    let pixels = if builder.precision().is_half() { cast_half(builder, &pixels) } else { pixels };
    let weight = builder.weight_plain(&format!("{TOWER}.embeddings.patch_embedding.weight"))?;
    let rows = vector_i64(builder, "patch_rows", &[whole(shape.hidden), -1]);
    let flat = reshaped(builder, &weight, &rows);
    let bias = builder.weight_plain(&format!("{TOWER}.embeddings.patch_embedding.bias"))?;
    let made = linear(builder, &pixels, &flat);
    Ok(binary(builder, "Add", &made, &bias))
}

fn places_embedded(builder: &mut Builder, shape: &SightShape) -> Result<String, PackFault> {
    let name = format!("{TOWER}.embeddings.position_embedding.weight");
    let places = u64::try_from(shape.side.saturating_mul(shape.side)).unwrap_or(u64::MAX);
    let held = builder.rows(&name).unwrap_or(0);
    if held != places {
        let side = shape.side;
        let grid = format!("gives a position grid of {side} by {side}, where the weights hold {held} positions");
        return Err(PackFault::Unfit(Unfit::Config(grid)));
    }
    let table = builder.weight_plain(&name)?;
    let picked = gathered(builder, &table, TAPS_INPUT, 0);
    let shares = if builder.precision().is_half() { cast_half(builder, SHARES_INPUT) } else { SHARES_INPUT.to_owned() };
    let shares = unsqueeze(builder, &shares, &[-1]);
    let weighed = binary(builder, "Mul", &picked, &shares);
    Ok(reduce_sum(builder, &weighed, &[2], 0))
}

fn fed(builder: &mut Builder, after: &str, layer: &str) -> Result<String, PackFault> {
    let risen = biased(builder, after, &format!("{layer}.mlp.fc1"))?;
    let risen = gelu_tanh(builder, &risen);
    biased(builder, &risen, &format!("{layer}.mlp.fc2"))
}

fn projected(builder: &mut Builder, states: &str, shape: &SightShape) -> Result<String, PackFault> {
    let after = evened(builder, states, &format!("{TOWER}.post_layernorm"), shape.eps)?;
    let before = evened(builder, &after, &format!("{PROJECTOR}.pre_norm"), PROJECTOR_EPS)?;
    let wide = shape.hidden.saturating_mul(shape.merge).saturating_mul(shape.merge);
    let by_block = vector_i64(builder, "by_block", &[0, -1, whole(wide)]);
    let blocks = reshaped(builder, &before, &by_block);
    let risen = biased(builder, &blocks, &format!("{PROJECTOR}.linear_1"))?;
    let risen = gelu_erf(builder, &risen);
    let fallen = biased(builder, &risen, &format!("{PROJECTOR}.linear_2"))?;
    Ok(widened(builder, &fallen))
}

fn inputs(patch: usize) -> Vec<ValueInfo> {
    let grid = |last: usize| {
        let last = Dimension::Fixed(u64::try_from(last).unwrap_or(u64::MAX));
        vec![Dimension::Named("rows".to_owned()), Dimension::Named("patches".to_owned()), last]
    };
    let pixels = patch.saturating_mul(patch).saturating_mul(RASTER_COLOURS);
    let given = |name: &str, element: Element, sides: Vec<Dimension>| ValueInfo {
        name: name.to_owned(),
        element,
        shape: sides,
    };
    let mut real = grid(0);
    real.pop();
    vec![
        given(PATCHES_INPUT, Element::Float, grid(pixels)),
        given(TAPS_INPUT, Element::Int64, grid(TAPS_EACH)),
        given(SHARES_INPUT, Element::Float, grid(TAPS_EACH)),
        given(PLACES_INPUT, Element::Int64, grid(PLACE_AXES)),
        given(REAL_INPUT, Element::Int64, real),
    ]
}

pub(crate) fn written(shape: &ReaderShape, layout: &Layout, precision: Precision) -> Result<Built, PackFault> {
    let sight = &shape.sight;
    let layout = layout.narrowed(|name| USED.iter().any(|start| name.starts_with(start)));
    let mut builder = Builder::new(layout, precision);
    let patches = patches_embedded(&mut builder, sight)?;
    let places = places_embedded(&mut builder, sight)?;
    let embedded = binary(&mut builder, "Add", &patches, &places);
    let turns = sight_turns(&mut builder, PLACES_INPUT, sight);
    let sizes = LayerSizes { layers: sight.layers, hidden: sight.hidden, heads: sight.heads, eps: sight.eps };
    let states = attended(&mut builder, embedded, &turns, &sizes, &SIGHT_LAYER)?;
    let features = projected(&mut builder, &states, sight)?;
    output_at(&mut builder, &features, FEATURES_INPUT);
    let signals = sight_signals(sight.patch, shape.hidden);
    builder.finish(signals.inputs, signals.outputs)
}

pub(crate) fn sight_signals(patch: usize, hidden: usize) -> GraphSignals {
    let width = Dimension::Fixed(u64::try_from(hidden).unwrap_or(u64::MAX));
    let sides = vec![Dimension::Named("rows".to_owned()), Dimension::Named("blocks".to_owned()), width];
    let made = ValueInfo { name: FEATURES_INPUT.to_owned(), element: Element::Float, shape: sides };
    GraphSignals { inputs: inputs(patch), outputs: vec![made] }
}

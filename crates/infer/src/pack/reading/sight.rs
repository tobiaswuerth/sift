use sift_model::onnx::{Dimension, Element, ValueInfo};
use sift_model::published_reader::{ReaderShape, SightShape};
use sift_model::unfit::Unfit;
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, Built, output_at};
use crate::pack::ops::{
    binary, cast_half, chosen, gathered, gelu_erf, gelu_tanh, layer_norm, linear, precise, reduce_sum, reshaped,
    scalar_f32, scalar_i64, scalar_wide, shared_out, transposed, unsqueeze, vector_i64, widened,
};
use crate::pack::precision::Precision;
use crate::pack::reading::GraphSignals;
use crate::pack::reading::seen::shut;
use crate::pack::reading::turns::{ReaderTurns, sight_turns, turned_by};
use crate::pack::shapes::{headed, joined};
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

fn whole(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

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

struct SightLayer<'a> {
    shape: &'a SightShape,
    turns: &'a ReaderTurns,
    seen: &'a str,
}

impl SightLayer<'_> {
    fn headed(&self, builder: &mut Builder, input: &str, part: &str) -> Result<String, PackFault> {
        let flat = biased(builder, input, part)?;
        let head = self.shape.hidden.checked_div(self.shape.heads).unwrap_or(0);
        Ok(headed(builder, &flat, self.shape.heads, head))
    }

    fn heard(&self, builder: &mut Builder, inner: &str, part: &str) -> Result<String, PackFault> {
        let query = self.headed(builder, inner, &format!("{part}.q_proj"))?;
        let query = turned_by(builder, &query, self.turns);
        let key = self.headed(builder, inner, &format!("{part}.k_proj"))?;
        let key = turned_by(builder, &key, self.turns);
        let value = self.headed(builder, inner, &format!("{part}.v_proj"))?;
        let head = self.shape.hidden.checked_div(self.shape.heads).unwrap_or(0);
        let size = f32::from(u16::try_from(head).unwrap_or(u16::MAX));
        let scale = scalar_f32(builder, "attention_scale", size.sqrt().recip())?;
        let query = binary(builder, "Mul", &query, &scale);
        let key = transposed(builder, &key, &[0, 1, 3, 2]);
        let scores = binary(builder, "MatMul", &query, &key);
        let shut = shut(builder)?;
        let masked = chosen(builder, self.seen, &scores, &shut);
        let weights = precise(builder, [&masked], |builder, [wide]| shared_out(builder, &wide));
        let mixed = binary(builder, "MatMul", &weights, &value);
        let flat = joined(builder, &mixed, self.shape.hidden);
        biased(builder, &flat, &format!("{part}.out_proj"))
    }

    fn written(&self, builder: &mut Builder, states: &str, number: usize) -> Result<String, PackFault> {
        let part = |name: &str| format!("{TOWER}.encoder.layers.{number}.{name}");
        let inner = evened(builder, states, &part("layer_norm1"), self.shape.eps)?;
        let spoken = self.heard(builder, &inner, &part("self_attn"))?;
        let summed = binary(builder, "Add", states, &spoken);
        let after = evened(builder, &summed, &part("layer_norm2"), self.shape.eps)?;
        let risen = biased(builder, &after, &part("mlp.fc1"))?;
        let risen = gelu_tanh(builder, &risen);
        let fallen = biased(builder, &risen, &part("mlp.fc2"))?;
        Ok(binary(builder, "Add", &summed, &fallen))
    }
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
    let mut states = binary(&mut builder, "Add", &patches, &places);
    let turns = sight_turns(&mut builder, PLACES_INPUT, sight);
    let zero = scalar_i64(&mut builder, "zero", 0);
    let real = binary(&mut builder, "Greater", REAL_INPUT, &zero);
    let seen = unsqueeze(&mut builder, &real, &[1, 2]);
    let layer = SightLayer { shape: sight, turns: &turns, seen: &seen };
    for number in 0..sight.layers {
        states = layer.written(&mut builder, &states, number)?;
    }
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

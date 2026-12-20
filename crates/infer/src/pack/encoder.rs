use sift_core::num::at;
use sift_model::published::{Published, Shape};
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{self, Builder, Built, PACK_MASK_INPUT, PACK_TOKENS_INPUT};
use crate::pack::ops;
use crate::pack::ops::{binary, gelu_erf, layer_norm, linear, sliced_last, vector_f32};
use crate::pack::{masks, output, pooling, rotary, shapes};

struct ModernWriter {
    far: rotary::Turning,
    near: rotary::Turning,
    whole: String,
    close: String,
    zero: String,
    shape: Shape,
}

impl ModernWriter {
    fn layer(&self, builder: &mut Builder, states: &str, number: usize) -> Result<String, PackFault> {
        let heard = self.heard(builder, states, number)?;
        let summed = binary(builder, "Add", states, &heard);
        let named = |part: &str| format!("layers.{number}.{part}.weight");
        let after_weight = builder.weight_body(&named("mlp_norm"))?;
        let after = layer_norm(builder, &summed, &after_weight, &self.zero, self.shape.eps);
        let wide_weight = builder.weight_body(&named("mlp.Wi"))?;
        let narrow_weight = builder.weight_body(&named("mlp.Wo"))?;
        let split = linear(builder, &after, &wide_weight);
        let Some(dims) = builder.weight_shape(&wide_weight) else {
            return Err(PackFault::WeightExtent(wide_weight));
        };
        let doubled = dims.first().copied().unwrap_or(0);
        let half = i64::try_from(doubled.checked_div(2).unwrap_or(0)).unwrap_or(i64::MAX);
        let full_width = i64::try_from(doubled).unwrap_or(i64::MAX);
        let left = sliced_last(builder, &split, 0, half);
        let right = sliced_last(builder, &split, half, full_width);
        let gated = gelu_erf(builder, &left);
        let multiplied = binary(builder, "Mul", &gated, &right);
        let down = linear(builder, &multiplied, &narrow_weight);
        Ok(binary(builder, "Add", &summed, &down))
    }

    fn heard(&self, builder: &mut Builder, states: &str, number: usize) -> Result<String, PackFault> {
        let full = self.shape.full.get(number).copied().unwrap_or(false);
        let (eps, heads, hidden) = (self.shape.eps, self.shape.heads, self.shape.hidden);
        let inner_dim = hidden.checked_div(heads).unwrap_or(1);
        let named = |part: &str| format!("layers.{number}.{part}.weight");
        let before = if number == 0 { None } else { Some(builder.weight_body(&named("attn_norm"))?) };
        let inner =
            before.map_or_else(|| states.to_owned(), |weight| layer_norm(builder, states, &weight, &self.zero, eps));
        let mixed_weight = builder.weight_body(&named("attn.Wqkv"))?;
        let out_weight = builder.weight_body(&named("attn.Wo"))?;
        let mixed = linear(builder, &inner, &mixed_weight);
        let hidden_width = i64::try_from(hidden).unwrap_or(i64::MAX);
        let doubled = hidden_width.saturating_mul(2);
        let tripled = hidden_width.saturating_mul(3);
        let query = sliced_last(builder, &mixed, 0, hidden_width);
        let key = sliced_last(builder, &mixed, hidden_width, doubled);
        let value = sliced_last(builder, &mixed, doubled, tripled);
        let query = shapes::headed(builder, &query, heads, inner_dim);
        let key = shapes::headed(builder, &key, heads, inner_dim);
        let value = shapes::headed(builder, &value, heads, inner_dim);
        let turns = if full { &self.far } else { &self.near };
        let query = rotary::turns(builder, &query, turns, inner_dim);
        let key = rotary::turns(builder, &key, turns, inner_dim);
        let seen = if full { &self.whole } else { &self.close };
        let heard =
            ops::attended(builder, &ops::Attention { query: &query, key: &key, value: &value, mask: seen }, inner_dim);
        let joined = shapes::joined(builder, &heard, hidden);
        Ok(linear(builder, &joined, &out_weight))
    }
}

pub(crate) fn written(published: &Published, layout: Layout, kept: u32) -> Result<Built, PackFault> {
    let shape = &published.shape;
    let mut builder = Builder::new(layout);
    let table = builder.weight_body("embeddings.tok_embeddings.weight")?;
    let first = builder.weight_body("embeddings.norm.weight")?;
    let last = builder.weight_body("final_norm.weight")?;
    let zero = vector_f32(&mut builder, "zero_bias", &vec![0.0; shape.hidden]);
    let looked = ops::gathered(&mut builder, &table, PACK_TOKENS_INPUT, 0);
    let states = layer_norm(&mut builder, &looked, &first, &zero, shape.eps);
    let whole = masks::padding_mask(&mut builder, PACK_MASK_INPUT);
    let reach = shape.window.checked_div(2).unwrap_or(0);
    let window = masks::window_mask(&mut builder, PACK_TOKENS_INPUT, reach);
    let close = masks::combined_mask(&mut builder, &whole, &window);
    let head_width = shape.hidden.checked_div(shape.heads).unwrap_or(1);
    let most = at(published.recipe.most_tokens);
    let far = rotary::turning_tables(&mut builder, most, head_width, shape.theta_full);
    let near = rotary::turning_tables(&mut builder, most, head_width, shape.theta_near);
    let writer = ModernWriter { far, near, whole, close, zero, shape: shape.clone() };
    let mut states = states;
    for number in 0..shape.layers {
        states = writer.layer(&mut builder, &states, number)?;
    }
    let states = layer_norm(&mut builder, &states, &last, &writer.zero, shape.eps);
    let pooled = pooling::pooled_states(&mut builder, &states, PACK_MASK_INPUT, published.recipe.pooling);
    let output = output::output_value(&mut builder, &pooled, kept, published)?;
    let inputs = vec![graph::tokens_input(PACK_TOKENS_INPUT), graph::tokens_input(PACK_MASK_INPUT)];
    builder.finish("modernbert", inputs, output)
}

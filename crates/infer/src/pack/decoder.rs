use sift_core::num::at;
use sift_model::published::{Published, Shape};
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{self, Builder, Built, PACK_MASK_INPUT, PACK_TOKENS_INPUT};
use crate::pack::ops;
use crate::pack::precision::Precision;
use crate::pack::{masks, output, pooling, rotary, shapes};

struct DecoderWriter {
    mask: String,
    turns: rotary::Turning,
    shape: Shape,
    stream_eps: f32,
}

impl DecoderWriter {
    fn layer(&self, builder: &mut Builder, states: &str, number: usize) -> Result<String, PackFault> {
        let heard = self.heard(builder, states, number)?;
        let summed = ops::binary(builder, "Add", states, &heard);
        let named = |part: &str| format!("layers.{number}.{part}.weight");
        let after_weight = builder.weight_body(&named("post_attention_layernorm"))?;
        let after = ops::rms_norm(builder, &summed, &after_weight, self.stream_eps);
        let gate_weight = builder.weight_body(&named("mlp.gate_proj"))?;
        let up_weight = builder.weight_body(&named("mlp.up_proj"))?;
        let down_weight = builder.weight_body(&named("mlp.down_proj"))?;
        let gate = ops::linear(builder, &after, &gate_weight);
        let gated = ops::silu(builder, &gate);
        let up = ops::linear(builder, &after, &up_weight);
        let multiplied = ops::binary(builder, "Mul", &gated, &up);
        let down = ops::linear(builder, &multiplied, &down_weight);
        Ok(ops::binary(builder, "Add", &summed, &down))
    }

    fn heard(&self, builder: &mut Builder, states: &str, number: usize) -> Result<String, PackFault> {
        let (eps, heads, shared, dim) = (self.shape.eps, self.shape.heads, self.shape.kv_heads, self.shape.head_dim);
        let named = |part: &str| format!("layers.{number}.{part}.weight");
        let before_weight = builder.weight_body(&named("input_layernorm"))?;
        let inner = ops::rms_norm(builder, states, &before_weight, self.stream_eps);
        let q_weight = builder.weight_body(&named("self_attn.q_proj"))?;
        let k_weight = builder.weight_body(&named("self_attn.k_proj"))?;
        let v_weight = builder.weight_body(&named("self_attn.v_proj"))?;
        let o_weight = builder.weight_body(&named("self_attn.o_proj"))?;
        let q_norm = builder.weight_body(&named("self_attn.q_norm"))?;
        let k_norm = builder.weight_body(&named("self_attn.k_norm"))?;
        let query = ops::linear(builder, &inner, &q_weight);
        let query = shapes::headed(builder, &query, heads, dim);
        let query = ops::rms_norm(builder, &query, &q_norm, eps);
        let query = rotary::turns(builder, &query, &self.turns, dim);
        let key = ops::linear(builder, &inner, &k_weight);
        let key = shapes::headed(builder, &key, shared, dim);
        let key = ops::rms_norm(builder, &key, &k_norm, eps);
        let key = rotary::turns(builder, &key, &self.turns, dim);
        let value = ops::linear(builder, &inner, &v_weight);
        let value = shapes::headed(builder, &value, shared, dim);
        let groups = heads.checked_div(shared).unwrap_or(1);
        let grouped = shapes::grouped(builder, &query, shared, groups);
        let heard = ops::attended(
            builder,
            &ops::Attention { query: &grouped.value, key: &key, value: &value, mask: &self.mask },
            dim,
        )?;
        let restored = shapes::ungrouped(builder, &heard, &grouped.shape);
        let joined = shapes::joined(builder, &restored, heads.saturating_mul(dim));
        Ok(ops::linear(builder, &joined, &o_weight))
    }
}

pub(crate) fn written(
    published: &Published,
    layout: Layout,
    width: u32,
    precision: Precision,
) -> Result<Built, PackFault> {
    let shape = &published.shape;
    let mut builder = Builder::new(layout, precision);
    let stream_eps = ops::stream_eps(&builder, shape.eps)?;
    let states = graph::token_states(&mut builder, "embed_tokens.weight")?;
    let mask = if shape.causal {
        let veil = masks::causal_mask(&mut builder, PACK_TOKENS_INPUT)?;
        let groups = i64::try_from(shape.heads.checked_div(shape.kv_heads).unwrap_or(1)).unwrap_or(1);
        masks::tiled(&mut builder, &veil, &[1, 1, groups, 1])
    } else {
        masks::padding_mask(&mut builder, PACK_MASK_INPUT)?
    };
    let turns =
        rotary::turning_tables(&mut builder, at(published.recipe.most_tokens), shape.head_dim, shape.theta_full)?;
    let writer = DecoderWriter { mask, turns, shape: shape.clone(), stream_eps };
    let mut states = states;
    for number in 0..shape.layers {
        states = writer.layer(&mut builder, &states, number)?;
    }
    let last = builder.weight_body("norm.weight")?;
    let states = ops::rms_norm(&mut builder, &states, &last, stream_eps);
    let pooled = pooling::pooled_states(&mut builder, &states, PACK_MASK_INPUT, published.recipe.pooling);
    let output = output::output_value(&mut builder, &pooled, width, published)?;
    let inputs = vec![graph::tokens_input(PACK_TOKENS_INPUT), graph::tokens_input(PACK_MASK_INPUT)];
    builder.finish(inputs, output)
}

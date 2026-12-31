use sift_model::published_reader::DecoderShape;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, output_at};
use crate::pack::maths::square_root;
use crate::pack::ops::{
    SliceSpan, binary, chosen, concat_values, linear, precise, reshaped, rms_norm, scalar_f32, shared_out, silu,
    sliced_last, sliced_span, transposed, vector_i64,
};
use crate::pack::reading::seen::{ReaderLengths, ReaderSeen, shut};
use crate::pack::reading::turns::{ReaderTurns, turned_by};
use crate::pack::shapes::{grouped, headed, joined, ungrouped};
use crate::session::decoding::cache_name;

const TO_THE_LAST: i64 = i64::MAX;

pub(crate) struct ReaderLayer<'a> {
    pub(crate) shape: &'a DecoderShape,
    pub(crate) asks_normed: bool,
    pub(crate) turns: &'a ReaderTurns,
    pub(crate) seen: &'a ReaderSeen,
    pub(crate) lengths: &'a ReaderLengths,
    pub(crate) eps: f32,
}

struct Readied {
    query: String,
    key: String,
    value: String,
}

#[derive(Clone, Copy)]
struct Mixing<'a> {
    weights: &'a str,
    held: &'a str,
    asked: &'a Readied,
    number: usize,
}

impl ReaderLayer<'_> {
    pub(crate) fn written(&self, builder: &mut Builder, states: &str, number: usize) -> Result<String, PackFault> {
        let asked = self.asked(builder, states, number)?;
        let heard = self.heard(builder, &asked, number)?;
        self.keep(builder, &asked, number);
        let named = |part: &str| format!("layers.{number}.{part}.weight");
        let o_weight = builder.weight_body(&named("self_attn.o_proj"))?;
        let spoken = linear(builder, &heard, &o_weight);
        let summed = binary(builder, "Add", states, &spoken);
        let after_weight = builder.weight_body(&named("post_attention_layernorm"))?;
        let after = rms_norm(builder, &summed, &after_weight, self.eps);
        let gate_weight = builder.weight_body(&named("mlp.gate_proj"))?;
        let up_weight = builder.weight_body(&named("mlp.up_proj"))?;
        let down_weight = builder.weight_body(&named("mlp.down_proj"))?;
        let gate = linear(builder, &after, &gate_weight);
        let gated = silu(builder, &gate);
        let up = linear(builder, &after, &up_weight);
        let both = binary(builder, "Mul", &gated, &up);
        let down = linear(builder, &both, &down_weight);
        Ok(binary(builder, "Add", &summed, &down))
    }

    fn asked(&self, builder: &mut Builder, states: &str, number: usize) -> Result<Readied, PackFault> {
        let (heads, shared, dim) = (self.shape.heads, self.shape.kv_heads, self.shape.head_dim);
        let named = |part: &str| format!("layers.{number}.{part}.weight");
        let before_weight = builder.weight_body(&named("input_layernorm"))?;
        let inner = rms_norm(builder, states, &before_weight, self.eps);
        let q_weight = builder.weight_body(&named("self_attn.q_proj"))?;
        let k_weight = builder.weight_body(&named("self_attn.k_proj"))?;
        let v_weight = builder.weight_body(&named("self_attn.v_proj"))?;
        let query = linear(builder, &inner, &q_weight);
        let query = headed(builder, &query, heads, dim);
        let query = self.even(builder, query, &named("self_attn.q_norm"))?;
        let query = turned_by(builder, &query, self.turns);
        let size = f32::from(u16::try_from(dim).unwrap_or(u16::MAX));
        let scale = scalar_f32(builder, "attention_scale", square_root(size).recip())?;
        let query = binary(builder, "Mul", &query, &scale);
        let key = linear(builder, &inner, &k_weight);
        let key = headed(builder, &key, shared, dim);
        let key = self.even(builder, key, &named("self_attn.k_norm"))?;
        let key = turned_by(builder, &key, self.turns);
        let value = linear(builder, &inner, &v_weight);
        let value = headed(builder, &value, shared, dim);
        Ok(Readied { query, key: transposed(builder, &key, &[0, 1, 3, 2]), value })
    }

    fn even(&self, builder: &mut Builder, input: String, part: &str) -> Result<String, PackFault> {
        if !self.asks_normed {
            return Ok(input);
        }
        let weight = builder.weight_body(part)?;
        Ok(rms_norm(builder, &input, &weight, self.shape.eps))
    }

    fn heard(&self, builder: &mut Builder, asked: &Readied, number: usize) -> Result<String, PackFault> {
        let (heads, shared, dim) = (self.shape.heads, self.shape.kv_heads, self.shape.head_dim);
        let groups = heads.checked_div(shared).unwrap_or(1);
        let folded = grouped(builder, &asked.query, shared, groups);
        let old = binary(builder, "MatMul", &folded.value, &cache_name("o", "k", number));
        let recent = binary(builder, "MatMul", &folded.value, &cache_name("r", "k", number));
        let own = binary(builder, "MatMul", &folded.value, &asked.key);
        let scores = concat_values(builder, &[old, recent, own], -1);
        let shared_wide = i64::try_from(shared).unwrap_or(i64::MAX);
        let front = vector_i64(builder, "by_group", &[0, shared_wide, i64::try_from(groups).unwrap_or(i64::MAX)]);
        let last = vector_i64(builder, "the_rest", &[-1]);
        let by_token = concat_values(builder, &[front, self.lengths.tokens.clone(), last], 0);
        let spread = reshaped(builder, &scores, &by_token);
        let shut = shut(builder)?;
        let masked = chosen(builder, &self.seen.seen, &spread, &shut);
        let weights = precise(builder, [&masked], |builder, [wide]| shared_out(builder, &wide));
        let flat = vector_i64(builder, "folded", &[0, shared_wide, -1]);
        let held = binary(builder, "Add", &self.lengths.old, &self.lengths.room);
        let all = binary(builder, "Add", &held, &self.lengths.tokens);
        let folded_shape = concat_values(builder, &[flat, all], 0);
        let weights = reshaped(builder, &weights, &folded_shape);
        let mixed = self.mixed(builder, &Mixing { weights: &weights, held: &held, asked, number });
        let restored = ungrouped(builder, &mixed, &folded.shape);
        Ok(joined(builder, &restored, heads.saturating_mul(dim)))
    }

    fn mixed(&self, builder: &mut Builder, mixing: &Mixing<'_>) -> String {
        let Mixing { weights, held, asked, number } = *mixing;
        let start = vector_i64(builder, "from_the_start", &[0]);
        let end = vector_i64(builder, "to_the_last", &[TO_THE_LAST]);
        let of_old = sliced_span(builder, weights, &SliceSpan { from: &start, until: &self.lengths.old, axis: 3 });
        let of_recent = sliced_span(builder, weights, &SliceSpan { from: &self.lengths.old, until: held, axis: 3 });
        let of_own = sliced_span(builder, weights, &SliceSpan { from: held, until: &end, axis: 3 });
        let old = binary(builder, "MatMul", &of_old, &cache_name("o", "v", number));
        let recent = binary(builder, "MatMul", &of_recent, &cache_name("r", "v", number));
        let own = binary(builder, "MatMul", &of_own, &asked.value);
        let both = binary(builder, "Add", &old, &recent);
        binary(builder, "Add", &both, &own)
    }

    fn keep(&self, builder: &mut Builder, asked: &Readied, number: usize) {
        output_at(builder, &asked.key, &cache_name("f", "k", number));
        output_at(builder, &asked.value, &cache_name("f", "v", number));
        let last_key = sliced_last(builder, &asked.key, -1, TO_THE_LAST);
        let from = vector_i64(builder, "the_last", &[-1]);
        let end = vector_i64(builder, "to_the_last", &[TO_THE_LAST]);
        let last_value = sliced_span(builder, &asked.value, &SliceSpan { from: &from, until: &end, axis: 2 });
        let keys = chosen(builder, &self.seen.key_written, &last_key, &cache_name("r", "k", number));
        let values = chosen(builder, &self.seen.value_written, &last_value, &cache_name("r", "v", number));
        output_at(builder, &keys, &format!("{}_out", cache_name("r", "k", number)));
        output_at(builder, &values, &format!("{}_out", cache_name("r", "v", number)));
    }
}

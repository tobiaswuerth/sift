use candle_core::{Result, Tensor};
use sift_model::published::Shape;

use crate::ops::{Turns, attended, headed, joined, linear, looked, padded, scaled, veil};
use crate::weights::Weights;

#[derive(Clone)]
struct DecoderLayer {
    before: Tensor,
    query: Tensor,
    key: Tensor,
    value: Tensor,
    out: Tensor,
    query_scale: Tensor,
    key_scale: Tensor,
    after: Tensor,
    gate: Tensor,
    up: Tensor,
    down: Tensor,
}

#[derive(Clone)]
pub(crate) struct Decoder {
    table: Tensor,
    layers: Vec<DecoderLayer>,
    last: Tensor,
    turns: Turns,
    shape: Shape,
}

impl Decoder {
    pub(crate) fn load(weights: &mut Weights, shape: &Shape, most: usize) -> Result<Self> {
        let table = weights.body("embed_tokens.weight")?;
        let mut layers = Vec::new();
        for number in 0..shape.layers {
            let named = |name: &str| format!("layers.{number}.{name}.weight");
            layers.push(DecoderLayer {
                before: weights.body(&named("input_layernorm"))?,
                query: weights.turned(&named("self_attn.q_proj"))?,
                key: weights.turned(&named("self_attn.k_proj"))?,
                value: weights.turned(&named("self_attn.v_proj"))?,
                out: weights.turned(&named("self_attn.o_proj"))?,
                query_scale: weights.body(&named("self_attn.q_norm"))?,
                key_scale: weights.body(&named("self_attn.k_norm"))?,
                after: weights.body(&named("post_attention_layernorm"))?,
                gate: weights.turned(&named("mlp.gate_proj"))?,
                up: weights.turned(&named("mlp.up_proj"))?,
                down: weights.turned(&named("mlp.down_proj"))?,
            });
        }
        let turns = Turns::new(most, shape.head_dim, shape.theta_full, &table)?;
        Ok(Self { table, layers, last: weights.body("norm.weight")?, turns, shape: shape.clone() })
    }

    pub(crate) fn states(&self, ids: &Tensor, lengths: &[usize]) -> Result<Tensor> {
        let length = ids.dim(1)?;
        let mut states = looked(&self.table, ids)?;
        let seen = self.seen(length, lengths, &states)?;
        for layer in &self.layers {
            states = states.broadcast_add(&self.heard(layer, &states, seen.as_ref())?)?;
            let inner = scaled(&states, &layer.after, self.shape.eps)?;
            let gated = linear(&inner, &layer.gate)?.silu()?.broadcast_mul(&linear(&inner, &layer.up)?)?;
            states = states.broadcast_add(&linear(&gated, &layer.down)?)?;
        }
        scaled(&states, &self.last, self.shape.eps)
    }

    fn seen(&self, length: usize, lengths: &[usize], like: &Tensor) -> Result<Option<Tensor>> {
        if self.shape.causal {
            let single = veil(length, |from, to| to <= from, like)?;
            let shared = self.shape.heads.checked_div(self.shape.kv_heads).unwrap_or(1);
            return Tensor::cat(&vec![&single; shared], 0).map(Some);
        }
        if lengths.iter().all(|held| *held == length) {
            return Ok(None);
        }
        padded(lengths, length, like).map(Some)
    }

    fn heard(&self, layer: &DecoderLayer, states: &Tensor, seen: Option<&Tensor>) -> Result<Tensor> {
        let inner = scaled(states, &layer.before, self.shape.eps)?;
        let (heads, shared) = (self.shape.heads, self.shape.kv_heads);
        let query = scaled(&headed(&linear(&inner, &layer.query)?, heads)?, &layer.query_scale, self.shape.eps)?;
        let key = scaled(&headed(&linear(&inner, &layer.key)?, shared)?, &layer.key_scale, self.shape.eps)?;
        let value = headed(&linear(&inner, &layer.value)?, shared)?;
        let key = self.turns.turned(&key)?;
        let query = self.turns.turned(&query)?;
        let (rows, _, length, width) = query.dims4()?;
        let group = heads.checked_div(shared).unwrap_or(1).saturating_mul(length);
        let query = query.reshape((rows, shared, group, width))?;
        let heard = attended(&query, &key, &value, seen)?.reshape((rows, heads, length, width))?;
        linear(&joined(&heard)?, &layer.out)
    }
}

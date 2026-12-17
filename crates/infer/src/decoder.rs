use candle_core::{Result, Tensor};
use sift_model::package::Shape;

use crate::ops::{Turns, attended, headed, joined, linear, looked, scaled, veil};
use crate::weights::Weights;

struct Layer {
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

pub(crate) struct Decoder {
    table: Tensor,
    layers: Vec<Layer>,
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
            layers.push(Layer {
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

    pub(crate) fn states(&self, ids: &Tensor) -> Result<Tensor> {
        let length = ids.dim(1)?;
        let mut states = looked(&self.table, ids)?;
        let groups = self.shape.heads / self.shape.kv_heads;
        let single = veil(length, |from, to| to <= from, &states)?;
        let earlier = Tensor::cat(&vec![&single; groups], 0)?;
        for layer in &self.layers {
            states = (&states + self.heard(layer, &states, &earlier)?)?;
            let inner = scaled(&states, &layer.after, self.shape.eps)?;
            let gated = (linear(&inner, &layer.gate)?.silu()? * linear(&inner, &layer.up)?)?;
            states = (&states + linear(&gated, &layer.down)?)?;
        }
        scaled(&states, &self.last, self.shape.eps)
    }

    fn heard(&self, layer: &Layer, states: &Tensor, earlier: &Tensor) -> Result<Tensor> {
        let inner = scaled(states, &layer.before, self.shape.eps)?;
        let (heads, shared) = (self.shape.heads, self.shape.kv_heads);
        let query = scaled(&headed(&linear(&inner, &layer.query)?, heads)?, &layer.query_scale, self.shape.eps)?;
        let key = scaled(&headed(&linear(&inner, &layer.key)?, shared)?, &layer.key_scale, self.shape.eps)?;
        let value = headed(&linear(&inner, &layer.value)?, shared)?;
        let key = self.turns.turned(&key)?;
        let query = self.turns.turned(&query)?;
        let (rows, _, length, width) = query.dims4()?;
        let query = query.reshape((rows, shared, (heads / shared) * length, width))?;
        let heard = attended(&query, &key, &value, Some(earlier))?.reshape((rows, heads, length, width))?;
        linear(&joined(&heard)?, &layer.out)
    }
}

use candle_core::{Result, Tensor};
use sift_model::package::Shape;

use crate::ops::{attended, centred, headed, joined, linear, looked, padded};
use crate::weights::Weights;

struct Dense {
    weight: Tensor,
    bias: Tensor,
}

struct Norm {
    weight: Tensor,
    bias: Tensor,
}

struct Layer {
    query: Dense,
    key: Dense,
    value: Dense,
    out: Dense,
    heard: Norm,
    wide: Dense,
    narrow: Dense,
    last: Norm,
}

pub(crate) struct Bert {
    words: Tensor,
    places: Tensor,
    kind: Tensor,
    first: Norm,
    layers: Vec<Layer>,
    shape: Shape,
}

impl Dense {
    fn load(weights: &mut Weights, name: &str) -> Result<Self> {
        Ok(Self { weight: weights.turned(&format!("{name}.weight"))?, bias: weights.body(&format!("{name}.bias"))? })
    }

    fn of(&self, input: &Tensor) -> Result<Tensor> {
        linear(input, &self.weight)?.broadcast_add(&self.bias)
    }
}

impl Norm {
    fn load(weights: &mut Weights, name: &str) -> Result<Self> {
        Ok(Self { weight: weights.body(&format!("{name}.weight"))?, bias: weights.body(&format!("{name}.bias"))? })
    }

    fn of(&self, input: &Tensor, eps: f32) -> Result<Tensor> {
        centred(input, (&self.weight, &self.bias), eps)
    }
}

impl Bert {
    pub(crate) fn load(weights: &mut Weights, shape: &Shape) -> Result<Self> {
        let words = weights.body("embeddings.word_embeddings.weight")?;
        let places = weights.body("embeddings.position_embeddings.weight")?;
        let kind = weights.body("embeddings.token_type_embeddings.weight")?.get(0)?;
        let first = Norm::load(weights, "embeddings.LayerNorm")?;
        let mut layers = Vec::new();
        for number in 0..shape.layers {
            let named = |name: &str| format!("encoder.layer.{number}.{name}");
            layers.push(Layer {
                query: Dense::load(weights, &named("attention.self.query"))?,
                key: Dense::load(weights, &named("attention.self.key"))?,
                value: Dense::load(weights, &named("attention.self.value"))?,
                out: Dense::load(weights, &named("attention.output.dense"))?,
                heard: Norm::load(weights, &named("attention.output.LayerNorm"))?,
                wide: Dense::load(weights, &named("intermediate.dense"))?,
                narrow: Dense::load(weights, &named("output.dense"))?,
                last: Norm::load(weights, &named("output.LayerNorm"))?,
            });
        }
        Ok(Self { words, places, kind, first, layers, shape: shape.clone() })
    }

    pub(crate) fn states(&self, ids: &Tensor, lengths: &[usize]) -> Result<Tensor> {
        let (rows, longest) = ids.dims2()?;
        let mut placed = Vec::with_capacity(rows * longest);
        for length in lengths {
            let held = (0..longest).map(|place| if place < *length { place + 1 } else { 0 });
            placed.extend(held.map(|place| self.shape.pad + u32::try_from(place).unwrap_or(u32::MAX)));
        }
        let placed = Tensor::from_vec(placed, (rows, longest), ids.device())?;
        let summed = (looked(&self.words, ids)? + looked(&self.places, &placed)?)?.broadcast_add(&self.kind)?;
        let eps = self.shape.eps;
        let mut states = self.first.of(&summed, eps)?;
        let even = lengths.iter().all(|length| *length == longest);
        let seen = if even { None } else { Some(padded(lengths, longest, &states)?) };
        let heads = self.shape.heads;
        for layer in &self.layers {
            let query = headed(&layer.query.of(&states)?, heads)?;
            let key = headed(&layer.key.of(&states)?, heads)?;
            let value = headed(&layer.value.of(&states)?, heads)?;
            let heard = joined(&attended(&query, &key, &value, seen.as_ref())?)?;
            let middle = layer.heard.of(&(&states + layer.out.of(&heard)?)?, eps)?;
            let inner = layer.wide.of(&middle)?.gelu_erf()?;
            states = layer.last.of(&(&middle + layer.narrow.of(&inner)?)?, eps)?;
        }
        Ok(states)
    }
}

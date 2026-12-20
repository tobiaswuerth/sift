use candle_core::{Result, Tensor};
use sift_model::published::Shape;

use crate::ops::{Shut, affine, attended, carried, centred, folded, headed, joined, linear, looked};
use crate::weights::Weights;

#[derive(Clone)]
struct Dense {
    weight: Tensor,
    bias: Tensor,
}

#[derive(Clone)]
struct Norm {
    weight: Tensor,
    bias: Tensor,
}

#[derive(Clone)]
struct BertLayer {
    query: Dense,
    key: Tensor,
    value: Tensor,
    out: Dense,
    heard: Norm,
    wide: Tensor,
    narrow: Dense,
    last: Norm,
}

#[derive(Clone)]
pub(crate) struct Bert {
    words: Tensor,
    places: Tensor,
    kind: Tensor,
    first: Norm,
    layers: Vec<BertLayer>,
    shape: Shape,
}

impl Dense {
    fn load(weights: &mut Weights, name: &str) -> Result<Self> {
        Ok(Self { weight: weights.turned(&format!("{name}.weight"))?, bias: weights.body(&format!("{name}.bias"))? })
    }

    fn of(&self, input: &Tensor) -> Result<Tensor> {
        affine(input, &self.weight, &self.bias)
    }
}

impl Norm {
    fn load(weights: &mut Weights, name: &str) -> Result<Self> {
        Ok(Self { weight: weights.body(&format!("{name}.weight"))?, bias: weights.body(&format!("{name}.bias"))? })
    }

    fn of(&self, input: &Tensor, eps: f32) -> Result<Tensor> {
        centred(input, &self.weight, &self.bias, eps)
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
            let passed = weights.body(&named("attention.self.value.bias"))?.unsqueeze(0)?;
            let out = Dense::load(weights, &named("attention.output.dense"))?;
            let bias = passed.matmul(&out.weight)?.squeeze(0)?.broadcast_add(&out.bias)?;
            let wide = Dense::load(weights, &named("intermediate.dense"))?;
            layers.push(BertLayer {
                query: Dense::load(weights, &named("attention.self.query"))?,
                key: weights.turned(&named("attention.self.key.weight"))?,
                value: weights.turned(&named("attention.self.value.weight"))?,
                out: Dense { weight: out.weight, bias },
                heard: Norm::load(weights, &named("attention.output.LayerNorm"))?,
                wide: folded(&wide.weight, &wide.bias)?,
                narrow: Dense::load(weights, &named("output.dense"))?,
                last: Norm::load(weights, &named("output.LayerNorm"))?,
            });
        }
        Ok(Self { words, places, kind, first, layers, shape: shape.clone() })
    }

    pub(crate) fn states(&self, ids: &Tensor, lengths: &[usize]) -> Result<Tensor> {
        let (rows, longest) = ids.dims2()?;
        let mut placed = Vec::with_capacity(rows.saturating_mul(longest));
        for length in lengths {
            let held = (0..longest).map(|place| if place < *length { place.saturating_add(1) } else { 0 });
            placed.extend(held.map(|place| self.shape.pad.saturating_add(u32::try_from(place).unwrap_or(u32::MAX))));
        }
        let placed = Tensor::from_vec(placed, (rows, longest), ids.device())?;
        let summed =
            looked(&self.words, ids)?.broadcast_add(&looked(&self.places, &placed)?)?.broadcast_add(&self.kind)?;
        let eps = self.shape.eps;
        let mut states = self.first.of(&summed, eps)?;
        let heads = self.shape.heads;
        let shut = Shut::new(lengths, longest, heads, &states)?;
        for layer in &self.layers {
            let query = headed(&layer.query.of(&states)?, heads)?;
            let key = headed(&linear(&states, &layer.key)?, heads)?;
            let (query, key) = match &shut {
                Some(shut) => {
                    let held = shut.on(&query, &key)?;
                    (held.query, held.key)
                }
                None => (query, key),
            };
            let value = headed(&linear(&states, &layer.value)?, heads)?;
            let heard = joined(&attended(&query, &key, &value, None)?)?;
            let middle = layer.heard.of(&states.broadcast_add(&layer.out.of(&heard)?)?, eps)?;
            let inner = carried(&middle, &layer.wide)?.gelu_erf()?;
            states = layer.last.of(&middle.broadcast_add(&layer.narrow.of(&inner)?)?, eps)?;
        }
        Ok(states)
    }
}

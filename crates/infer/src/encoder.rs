use candle_core::{D, DType, Result, Tensor};
use sift_model::published::Shape;

use crate::ops::{Turns, attended, centred, headed, joined, linear, looked, padded, veil};
use crate::weights::Weights;

#[derive(Clone)]
struct ModernLayer {
    before: Option<Tensor>,
    mixed: Tensor,
    out: Tensor,
    after: Tensor,
    wide: Tensor,
    narrow: Tensor,
}

#[derive(Clone)]
pub(crate) struct Classifier {
    dense: Tensor,
    scale: Tensor,
    none: Tensor,
    weight: Tensor,
    bias: Option<Tensor>,
}

#[derive(Clone)]
pub(crate) struct ModernBert {
    table: Tensor,
    first: Tensor,
    none: Tensor,
    layers: Vec<ModernLayer>,
    last: Tensor,
    far: Turns,
    near: Turns,
    shape: Shape,
}

impl ModernBert {
    pub(crate) fn load(weights: &mut Weights, shape: &Shape, most: usize) -> Result<Self> {
        let table = weights.body("embeddings.tok_embeddings.weight")?;
        let first = weights.body("embeddings.norm.weight")?;
        let mut layers = Vec::new();
        for number in 0..shape.layers {
            let named = |name: &str| format!("layers.{number}.{name}.weight");
            layers.push(ModernLayer {
                before: if number == 0 { None } else { Some(weights.body(&named("attn_norm"))?) },
                mixed: weights.turned(&named("attn.Wqkv"))?,
                out: weights.turned(&named("attn.Wo"))?,
                after: weights.body(&named("mlp_norm"))?,
                wide: weights.turned(&named("mlp.Wi"))?,
                narrow: weights.turned(&named("mlp.Wo"))?,
            });
        }
        let width = shape.hidden.checked_div(shape.heads).unwrap_or(1);
        let far = Turns::new(most, width, shape.theta_full, &table)?;
        let near = Turns::new(most, width, shape.theta_near, &table)?;
        let (last, none) = (weights.body("final_norm.weight")?, first.zeros_like()?);
        Ok(Self { table, first, none, layers, last, far, near, shape: shape.clone() })
    }

    pub(crate) fn states(&self, ids: &Tensor, lengths: &[usize]) -> Result<Tensor> {
        let length = ids.dim(1)?;
        let eps = self.shape.eps;
        let mut states = centred(&looked(&self.table, ids)?, &self.first, &self.none, eps)?;
        let even = lengths.iter().all(|held| *held == length);
        let whole = if even { None } else { Some(padded(lengths, length, &states)?) };
        let reach = self.shape.window / 2;
        let window = veil(length, |from, to| from.abs_diff(to) <= reach, &states)?;
        let close = match &whole {
            Some(whole) => whole.broadcast_add(&window)?,
            None => window,
        };
        for (layer, full) in self.layers.iter().zip(&self.shape.full) {
            let (turns, seen) = if *full { (&self.far, whole.as_ref()) } else { (&self.near, Some(&close)) };
            states = states.broadcast_add(&self.heard(layer, &states, turns, seen)?)?;
            let split = linear(&centred(&states, &layer.after, &self.none, eps)?, &layer.wide)?;
            let half = split.dim(D::Minus1)?.checked_div(2).unwrap_or(0);
            let gated =
                split.narrow(D::Minus1, 0, half)?.gelu_erf()?.broadcast_mul(&split.narrow(D::Minus1, half, half)?)?;
            states = states.broadcast_add(&linear(&gated, &layer.narrow)?)?;
        }
        centred(&states, &self.last, &self.none, eps)
    }

    fn heard(&self, layer: &ModernLayer, states: &Tensor, turns: &Turns, seen: Option<&Tensor>) -> Result<Tensor> {
        let inner = match &layer.before {
            Some(scale) => centred(states, scale, &self.none, self.shape.eps)?,
            None => states.clone(),
        };
        let mixed = linear(&inner, &layer.mixed)?;
        let hidden = self.shape.hidden;
        let part = |number: usize| {
            let offset = number.saturating_mul(hidden);
            headed(&mixed.narrow(D::Minus1, offset, hidden)?, self.shape.heads)
        };
        let heard = attended(&turns.turned(&part(0)?)?, &turns.turned(&part(1)?)?, &part(2)?, seen)?;
        linear(&joined(&heard)?, &layer.out)
    }
}

impl Classifier {
    pub(crate) fn load(weights: &mut Weights) -> Result<Self> {
        let scale = weights.plain("head.norm.weight")?;
        Ok(Self {
            dense: weights.plain("head.dense.weight")?.t()?.contiguous()?,
            none: scale.zeros_like()?,
            scale,
            weight: weights.plain("classifier.weight")?.t()?.contiguous()?,
            bias: weights.spare("classifier.bias")?,
        })
    }

    pub(crate) fn kind(&self) -> DType {
        self.dense.dtype()
    }

    pub(crate) fn scored(&self, pooled: &Tensor, eps: f32) -> Result<Tensor> {
        let inner = centred(&linear(pooled, &self.dense)?.gelu_erf()?, &self.scale, &self.none, eps)?;
        let scores = linear(&inner, &self.weight)?;
        match &self.bias {
            Some(bias) => scores.broadcast_add(bias),
            None => Ok(scores),
        }
    }
}

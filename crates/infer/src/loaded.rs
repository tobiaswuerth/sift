use candle_core::{D, DType, Device, Error, IndexOp, Result, Tensor};
use sift_core::num::at;
use sift_model::published::{Family, Pooling, Published};

use crate::bert::Bert;
use crate::decoder::Decoder;
use crate::encoder::{Classifier, ModernBert};
use crate::ops::tokens;
use crate::weights::Weights;

#[derive(Clone)]
enum Body {
    Decoder(Decoder),
    ModernBert(ModernBert),
    Bert(Bert),
}

#[derive(Clone)]
pub struct Loaded {
    body: Body,
    head: Option<Classifier>,
    project: Option<Tensor>,
    squashed: bool,
    width: usize,
    pooling: Pooling,
    pad: u32,
    eps: f32,
    device: Device,
}

impl Loaded {
    pub fn load(package: &Published) -> Result<Self> {
        let device = Device::cuda_if_available(0)?;
        let kind = if device.is_cuda() { DType::BF16 } else { DType::F32 };
        let stored = candle_core::safetensors::load(package.weights(), &Device::Cpu)?;
        let mut weights = Weights::new(stored, kind, device.clone());
        let most = at(package.recipe.most_tokens);
        let body = match package.shape.family {
            Family::Qwen3 => Body::Decoder(Decoder::load(&mut weights, &package.shape, most)?),
            Family::ModernBert => Body::ModernBert(ModernBert::load(&mut weights, &package.shape, most)?),
            Family::Bert => Body::Bert(Bert::load(&mut weights, &package.shape)?),
        };
        let head = if package.recipe.ranks { Some(Classifier::load(&mut weights)?) } else { None };
        let projected = !package.recipe.ranks && at(package.recipe.pooled) != package.shape.hidden;
        let project = if projected { Some(weights.plain("linear.weight")?.to_dtype(DType::F32)?.t()?) } else { None };
        let recipe = &package.recipe;
        let (squashed, width) = (recipe.squashed, at(if recipe.ranks { recipe.pooled } else { recipe.width }));
        let (pooling, pad, eps) = (recipe.pooling, package.shape.pad, package.shape.eps);
        Ok(Self { body, head, project, squashed, width, pooling, pad, eps, device })
    }

    #[must_use]
    pub fn device(&self) -> &'static str {
        if self.device.is_cuda() { "cuda:0" } else { "cpu" }
    }

    pub fn embed(&self, rows: &[Vec<u32>]) -> Result<Vec<f32>> {
        let pooled = self.pooled(rows)?;
        let pooled = match &self.project {
            Some(project) => pooled.matmul(project)?,
            None => pooled,
        };
        let pooled = if self.squashed { pooled.tanh()? } else { pooled };
        let pooled = pooled.narrow(D::Minus1, 0, self.width)?;
        let size = pooled.sqr()?.sum_keepdim(D::Minus1)?.sqrt()?;
        pooled.broadcast_div(&size)?.flatten_all()?.to_vec1::<f32>()
    }

    pub fn score(&self, rows: &[Vec<u32>]) -> Result<Vec<f32>> {
        let head = self.head.as_ref().ok_or_else(|| Error::Msg("this model embeds and does not rank".to_owned()))?;
        let pooled = self.pooled(rows)?;
        let scores = head.scored(&pooled.to_dtype(head.kind())?, self.eps)?;
        scores.to_dtype(DType::F32)?.flatten_all()?.to_vec1::<f32>()
    }

    fn pooled(&self, rows: &[Vec<u32>]) -> Result<Tensor> {
        let batch = tokens(rows, self.pad, &self.device)?;
        let (ids, lengths) = (&batch.ids, batch.lengths.as_slice());
        let states = match &self.body {
            Body::Decoder(decoder) => decoder.states(ids, lengths)?,
            Body::ModernBert(encoder) => encoder.states(ids, lengths)?,
            Body::Bert(bert) => bert.states(ids, lengths)?,
        };
        let states = states.to_dtype(DType::F32)?;
        match self.pooling {
            Pooling::First => states.i((.., 0)),
            Pooling::Last => {
                let ends = lengths.iter().enumerate().map(|(row, length)| states.i((row, length.saturating_sub(1))));
                Tensor::stack(&ends.collect::<Result<Vec<Tensor>>>()?, 0)
            }
            Pooling::Mean => mean(&states, lengths),
        }
    }
}

fn mean(states: &Tensor, lengths: &[usize]) -> Result<Tensor> {
    let (rows, longest, _) = states.dims3()?;
    let mut kept = Vec::with_capacity(rows.saturating_mul(longest));
    for length in lengths {
        kept.extend((0..longest).map(|place| if place < *length { 1.0_f32 } else { 0.0 }));
    }
    let kept = Tensor::from_vec(kept, (rows, longest, 1), states.device())?;
    let counts: Vec<f32> = lengths.iter().map(|length| f32::from(u16::try_from(*length).unwrap_or(u16::MAX))).collect();
    let counts = Tensor::from_vec(counts, (rows, 1), states.device())?;
    states.broadcast_mul(&kept)?.sum(1)?.broadcast_div(&counts)
}

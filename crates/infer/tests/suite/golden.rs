use std::error::Error;

use sift_testkit::tiny::{Pooled, TinyModel};

pub(crate) const ROW: [u32; 5] = [1, 3, 4, 5, 2];

pub(crate) const BIASLESS_RANKER: f32 = -0.411_391_32;

const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/golden/vectors.txt");

fn family(named: &str) -> Option<TinyModel> {
    match named {
        "Qwen3" => Some(TinyModel::Qwen3),
        "Qwen3Mha" => Some(TinyModel::Qwen3Mha),
        "Qwen3Both" => Some(TinyModel::Qwen3Both),
        "Qwen3Wide" => Some(TinyModel::Qwen3Wide),
        "ModernBert" => Some(TinyModel::ModernBert),
        "Ranker" => Some(TinyModel::Ranker),
        "Bert" => Some(TinyModel::Bert),
        _ => None,
    }
}

fn pooling(named: &str) -> Option<Pooled> {
    match named {
        "Last" => Some(Pooled::Last),
        "First" => Some(Pooled::First),
        "Mean" => Some(Pooled::Mean),
        _ => None,
    }
}

pub(crate) fn expected(kind: TinyModel, pooled: Pooled) -> Result<Vec<f32>, Box<dyn Error>> {
    let text = std::fs::read_to_string(GOLDEN)?;
    for line in text.lines() {
        let mut parts = line.split_whitespace();
        let Some(model) = parts.next() else { continue };
        let Some(chosen) = parts.next() else { continue };
        if family(model) == Some(kind) && pooling(chosen) == Some(pooled) {
            return parts.map(|value| Ok(value.parse::<f32>()?)).collect();
        }
    }
    Err(format!("no golden vector for {kind:?} {pooled:?}").into())
}

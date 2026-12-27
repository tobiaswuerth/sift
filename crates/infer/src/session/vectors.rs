use sift_core::num::unit;

use crate::session::Breakdown;

pub(super) fn cosine(actual: &[f32], wanted: &[f32]) -> Result<f64, Breakdown> {
    if actual.len() != wanted.len() {
        let found = format!("the reference holds {} values but the graph answered {}", wanted.len(), actual.len());
        return Err(Breakdown::Shape(found));
    }
    let (mut dot, mut left, mut right) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (one, other) in actual.iter().zip(wanted) {
        let given = f64::from(*one);
        let expected = f64::from(*other);
        dot = given.mul_add(expected, dot);
        left = given.mul_add(given, left);
        right = expected.mul_add(expected, right);
    }
    Ok(dot / (left.sqrt() * right.sqrt()))
}

pub(super) fn finite(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}

pub(super) fn sound(values: &[f32]) -> Result<Vec<f32>, Breakdown> {
    if finite(values) { Ok(values.to_vec()) } else { Err(Breakdown::Number) }
}

pub(crate) fn meaningless(vectors: &[Vec<f32>]) -> bool {
    !vectors.is_empty() && !vectors.iter().any(|vector| unit(vector))
}

pub(crate) fn scoreless(scores: &[f32]) -> bool {
    !scores.is_empty() && !scores.iter().any(|score| score.is_finite())
}

pub(crate) fn unsound(vectors: &[Vec<f32>]) -> Breakdown {
    if vectors.iter().all(|vector| finite(vector)) { Breakdown::Length } else { Breakdown::Number }
}

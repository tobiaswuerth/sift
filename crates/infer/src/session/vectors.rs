use crate::session::Breakdown;

pub(super) fn cosine(actual: &[f32], wanted: &[f32]) -> Result<f64, Breakdown> {
    if actual.len() != wanted.len() {
        let found = format!("the reference holds {} values but the graph answered {}", wanted.len(), actual.len());
        return Err(Breakdown::Shape(found));
    }
    if actual.iter().any(|value| !value.is_finite()) {
        return Err(Breakdown::Number);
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

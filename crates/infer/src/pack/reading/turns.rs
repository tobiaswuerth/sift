use std::iter::repeat_n;

use sift_model::published_reader::ReaderShape;

use crate::pack::graph::Builder;
use crate::pack::ops::{
    binary, cast_float, cast_half, concat_values, gathered, sliced_last, transposed, unary, unsqueeze, vector_i64,
    vector_wide,
};
use crate::pack::precision::narrowed;

pub(crate) struct ReaderTurns {
    cos: String,
    sin: String,
    width: usize,
}

fn rate(turn: usize, shape: &ReaderShape) -> f32 {
    let step = f64::from(u32::try_from(turn.saturating_mul(2)).unwrap_or(u32::MAX));
    let width = f64::from(u32::try_from(shape.head_dim).unwrap_or(u32::MAX));
    narrowed(shape.theta.powf(step / width).recip())
}

pub(crate) fn reader_turns(builder: &mut Builder, positions: &str, shape: &ReaderShape) -> ReaderTurns {
    let sections = shape.sections();
    let numbered = sections.iter().zip(0_i64..).flat_map(|(count, section)| repeat_n(section, *count));
    let section_of: Vec<i64> = numbered.collect();
    let rates: Vec<f32> = (0..shape.head_dim.div_euclid(2)).map(|turn| rate(turn, shape)).collect();
    let by_token = transposed(builder, positions, &[1, 2, 0]);
    let numbers = cast_float(builder, &by_token);
    let picks = vector_i64(builder, "section_of", &section_of);
    let per_turn = gathered(builder, &numbers, &picks, 2);
    let rates = vector_wide(builder, "turn_rates", &rates);
    let angles = binary(builder, "Mul", &per_turn, &rates);
    let angles = unsqueeze(builder, &angles, &[1]);
    let (cos, sin) = (unary(builder, "Cos", &angles), unary(builder, "Sin", &angles));
    if builder.precision().is_half() {
        let (cos, sin) = (cast_half(builder, &cos), cast_half(builder, &sin));
        return ReaderTurns { cos, sin, width: shape.head_dim };
    }
    ReaderTurns { cos, sin, width: shape.head_dim }
}

pub(crate) fn turned_by(builder: &mut Builder, input: &str, turns: &ReaderTurns) -> String {
    let half = i64::try_from(turns.width.div_euclid(2)).unwrap_or(0);
    let full = i64::try_from(turns.width).unwrap_or(i64::MAX);
    let first = sliced_last(builder, input, 0, half);
    let second = sliced_last(builder, input, half, full);
    let kept = binary(builder, "Mul", &first, &turns.cos);
    let crossed = binary(builder, "Mul", &second, &turns.sin);
    let front = binary(builder, "Sub", &kept, &crossed);
    let stayed = binary(builder, "Mul", &second, &turns.cos);
    let brought = binary(builder, "Mul", &first, &turns.sin);
    let back = binary(builder, "Add", &stayed, &brought);
    concat_values(builder, &[front, back], -1)
}

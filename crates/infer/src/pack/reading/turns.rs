use std::iter::repeat_n;

use sift_model::published_describer::TowerShape;
use sift_model::published_reader::{DecoderShape, SightShape};

use crate::pack::graph::Builder;
use crate::pack::maths::power;
use crate::pack::ops::{
    binary, cast_float, cast_half, concat_values, gathered, reshaped, sliced_last, transposed, unary, unsqueeze,
    vector_i64, vector_wide,
};
use crate::pack::precision::narrowed;

pub(crate) struct ReaderTurns {
    cos: String,
    sin: String,
    width: usize,
}

fn rate(turn: usize, span: usize, theta: f64) -> f32 {
    let step = f64::from(u32::try_from(turn.saturating_mul(2)).unwrap_or(u32::MAX));
    let width = f64::from(u32::try_from(span).unwrap_or(u32::MAX));
    narrowed(power(theta, step / width).recip())
}

fn turns_of(builder: &mut Builder, angles: &str, width: usize) -> ReaderTurns {
    let angles = unsqueeze(builder, angles, &[1]);
    let (cos, sin) = (unary(builder, "Cos", &angles), unary(builder, "Sin", &angles));
    if builder.precision().is_half() {
        let (cos, sin) = (cast_half(builder, &cos), cast_half(builder, &sin));
        return ReaderTurns { cos, sin, width };
    }
    ReaderTurns { cos, sin, width }
}

pub(crate) fn sight_turns(builder: &mut Builder, places: &str, shape: &SightShape) -> ReaderTurns {
    let head = shape.hidden.checked_div(shape.heads).unwrap_or(0);
    let span = head.div_euclid(2);
    let rates: Vec<f32> = (0..span.div_euclid(2)).map(|turn| rate(turn, span, shape.theta)).collect();
    let numbers = cast_float(builder, places);
    let numbers = unsqueeze(builder, &numbers, &[-1]);
    let rates = vector_wide(builder, "sight_rates", &rates);
    let angles = binary(builder, "Mul", &numbers, &rates);
    let by_patch = vector_i64(builder, "by_patch", &[0, 0, -1]);
    let angles = reshaped(builder, &angles, &by_patch);
    turns_of(builder, &angles, head)
}

pub(crate) fn tower_turns(builder: &mut Builder, places: &str, shape: &TowerShape) -> ReaderTurns {
    let head = shape.hidden.checked_div(shape.heads).unwrap_or(0);
    let each = head.div_euclid(4);
    let by_axis = |axis: usize| (0..each).map(move |turn| turn.saturating_mul(2).saturating_add(axis));
    let rates: Vec<f32> = [0, 1].into_iter().flat_map(by_axis).map(|turn| rate(turn, head, shape.theta)).collect();
    let numbers = cast_float(builder, places);
    let numbers = unsqueeze(builder, &numbers, &[-1]);
    let rates = vector_wide(builder, "tower_rates", &rates);
    let two_rows = vector_i64(builder, "two_rows", &[2, -1]);
    let rates = reshaped(builder, &rates, &two_rows);
    let angles = binary(builder, "Mul", &numbers, &rates);
    let by_patch = vector_i64(builder, "by_patch", &[0, 0, -1]);
    let angles = reshaped(builder, &angles, &by_patch);
    turns_of(builder, &angles, head)
}

pub(crate) fn reader_turns(builder: &mut Builder, positions: &str, shape: &DecoderShape) -> ReaderTurns {
    let sections = shape.sections();
    let numbered = sections.iter().zip(0_i64..).flat_map(|(count, section)| repeat_n(section, *count));
    let section_of: Vec<i64> = numbered.collect();
    let rates: Vec<f32> =
        (0..shape.head_dim.div_euclid(2)).map(|turn| rate(turn, shape.head_dim, shape.theta)).collect();
    let by_token = transposed(builder, positions, &[1, 2, 0]);
    let numbers = cast_float(builder, &by_token);
    let picks = vector_i64(builder, "section_of", &section_of);
    let per_turn = gathered(builder, &numbers, &picks, 2);
    let rates = vector_wide(builder, "turn_rates", &rates);
    let angles = binary(builder, "Mul", &per_turn, &rates);
    turns_of(builder, &angles, shape.head_dim)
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

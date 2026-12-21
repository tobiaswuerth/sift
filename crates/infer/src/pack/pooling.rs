use sift_model::published::Pooling;

use crate::pack::graph::Builder;
use crate::pack::ops::{
    binary, cast_number, concat_values, gathered, range_values, reduce_sum, reshaped, scalar_i64, shape_of, shape_part,
    shape_scalar, squeeze, unsqueeze, vector_i64,
};

pub(crate) fn pooled_states(builder: &mut Builder, states: &str, attention_mask: &str, pooling: Pooling) -> String {
    match pooling {
        Pooling::First => first(builder, states),
        Pooling::Last => last(builder, states, attention_mask),
        Pooling::Mean => mean(builder, states, attention_mask),
    }
}

fn first(builder: &mut Builder, states: &str) -> String {
    let zero = vector_i64(builder, "first_index", &[0]);
    let picked = gathered(builder, states, &zero, 1);
    squeeze(builder, &picked, &[1])
}

fn last(builder: &mut Builder, states: &str, attention_mask: &str) -> String {
    let lengths = reduce_sum(builder, attention_mask, &[1], 0);
    let shape = shape_of(builder, states);
    let rows_limit = shape_scalar(builder, &shape, 0);
    let zero = scalar_i64(builder, "zero", 0);
    let one = scalar_i64(builder, "one", 1);
    let row_ids = range_values(builder, &zero, &rows_limit, &one);
    let length_count = shape_scalar(builder, &shape, 1);
    let stride = binary(builder, "Mul", &row_ids, &length_count);
    let offset = binary(builder, "Sub", &lengths, &one);
    let flat_indices = binary(builder, "Add", &stride, &offset);
    let rows_part = shape_part(builder, &shape, 0);
    let length_part = shape_part(builder, &shape, 1);
    let width_part = shape_part(builder, &shape, 2);
    let count = binary(builder, "Mul", &rows_part, &length_part);
    let flat_shape = concat_values(builder, &[count, width_part], 0);
    let flat = reshaped(builder, states, &flat_shape);
    gathered(builder, &flat, &flat_indices, 0)
}

fn mean(builder: &mut Builder, states: &str, attention_mask: &str) -> String {
    if builder.precision().is_half() {
        let wide = crate::pack::ops::cast_float(builder, states);
        let weights = crate::pack::ops::cast_float(builder, attention_mask);
        let counts = reduce_sum(builder, &weights, &[1], 1);
        let expanded = unsqueeze(builder, &weights, &[2]);
        let masked = binary(builder, "Mul", &wide, &expanded);
        let total = reduce_sum(builder, &masked, &[1], 0);
        let divided = binary(builder, "Div", &total, &counts);
        return crate::pack::ops::cast_half(builder, &divided);
    }
    let weights = cast_number(builder, attention_mask);
    let counts = reduce_sum(builder, &weights, &[1], 1);
    let expanded = unsqueeze(builder, &weights, &[2]);
    let masked = binary(builder, "Mul", states, &expanded);
    let total = reduce_sum(builder, &masked, &[1], 0);
    binary(builder, "Div", &total, &counts)
}

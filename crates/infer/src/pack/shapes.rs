use crate::pack::graph::Builder;
use crate::pack::ops::{binary, concat_values, reshaped, shape_of, shape_part, transposed, vector_i64};

pub(crate) fn headed(builder: &mut Builder, input: &str, heads: usize, inner: usize) -> String {
    let shape = shape_of(builder, input);
    let rows = shape_part(builder, &shape, 0);
    let length = shape_part(builder, &shape, 1);
    let heads_name = vector_i64(builder, "heads", &[i64::try_from(heads).unwrap_or(i64::MAX)]);
    let inner_name = vector_i64(builder, "inner", &[i64::try_from(inner).unwrap_or(i64::MAX)]);
    let wanted = concat_values(builder, &[rows, length, heads_name, inner_name], 0);
    let shaped = reshaped(builder, input, &wanted);
    transposed(builder, &shaped, &[0, 2, 1, 3])
}

pub(crate) fn joined(builder: &mut Builder, input: &str, width: usize) -> String {
    let turned = transposed(builder, input, &[0, 2, 1, 3]);
    let shape = shape_of(builder, &turned);
    let rows = shape_part(builder, &shape, 0);
    let length = shape_part(builder, &shape, 1);
    let width_name = vector_i64(builder, "width", &[i64::try_from(width).unwrap_or(i64::MAX)]);
    let wanted = concat_values(builder, &[rows, length, width_name], 0);
    reshaped(builder, &turned, &wanted)
}

pub(crate) struct Grouped {
    pub(crate) value: String,
    pub(crate) shape: String,
}

pub(crate) fn grouped(builder: &mut Builder, query: &str, kv_heads: usize, groups: usize) -> Grouped {
    let shape = shape_of(builder, query);
    let rows = shape_part(builder, &shape, 0);
    let length = shape_part(builder, &shape, 2);
    let inner = shape_part(builder, &shape, 3);
    let shared = vector_i64(builder, "kv_heads", &[i64::try_from(kv_heads).unwrap_or(i64::MAX)]);
    let times = vector_i64(builder, "groups", &[i64::try_from(groups).unwrap_or(i64::MAX)]);
    let span = binary(builder, "Mul", &length, &times);
    let wanted = concat_values(builder, &[rows, shared, span, inner], 0);
    let value = reshaped(builder, query, &wanted);
    Grouped { value, shape }
}

pub(crate) fn ungrouped(builder: &mut Builder, input: &str, shape: &str) -> String {
    reshaped(builder, input, shape)
}

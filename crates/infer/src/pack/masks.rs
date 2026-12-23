use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::ops::{
    binary, chosen, range_values, reduce_sum, scalar_f32, scalar_i64, shape_of, shape_scalar, unary, unsqueeze,
    vector_i64,
};

const SHUT_VALUE: f32 = -1.0e30;
const SHUT_HALF: f32 = -1.0e4;

pub(crate) fn positions(builder: &mut Builder, ids: &str) -> String {
    let shape = shape_of(builder, ids);
    let limit = shape_scalar(builder, &shape, 1);
    let zero = scalar_i64(builder, "zero", 0);
    let one = scalar_i64(builder, "one", 1);
    range_values(builder, &zero, &limit, &one)
}

fn masked_by(builder: &mut Builder, condition: &str) -> Result<String, PackFault> {
    let open = scalar_f32(builder, "open_value", 0.0)?;
    let floor = if builder.precision().is_half() { SHUT_HALF } else { SHUT_VALUE };
    let shut = scalar_f32(builder, "shut_value", floor)?;
    Ok(chosen(builder, condition, &open, &shut))
}

pub(crate) fn present(builder: &mut Builder, attention_mask: &str) -> String {
    let places = positions(builder, attention_mask);
    let columns = unsqueeze(builder, &places, &[0]);
    let lengths = reduce_sum(builder, attention_mask, &[1], 1);
    binary(builder, "Less", &columns, &lengths)
}

pub(crate) fn padding_mask(builder: &mut Builder, attention_mask: &str) -> Result<String, PackFault> {
    let present = present(builder, attention_mask);
    let shaped = unsqueeze(builder, &present, &[1, 2]);
    masked_by(builder, &shaped)
}

pub(crate) fn causal_mask(builder: &mut Builder, ids: &str) -> Result<String, PackFault> {
    let places = positions(builder, ids);
    let rows = unsqueeze(builder, &places, &[1]);
    let columns = unsqueeze(builder, &places, &[0]);
    let present = binary(builder, "GreaterOrEqual", &rows, &columns);
    let shaped = unsqueeze(builder, &present, &[0, 1]);
    masked_by(builder, &shaped)
}

pub(crate) fn window_mask(builder: &mut Builder, ids: &str, reach: usize) -> Result<String, PackFault> {
    let places = positions(builder, ids);
    let rows = unsqueeze(builder, &places, &[1]);
    let columns = unsqueeze(builder, &places, &[0]);
    let distance = binary(builder, "Sub", &rows, &columns);
    let span = unary(builder, "Abs", &distance);
    let limit = scalar_i64(builder, "reach", i64::try_from(reach).unwrap_or(i64::MAX));
    let present = binary(builder, "LessOrEqual", &span, &limit);
    let shaped = unsqueeze(builder, &present, &[0, 1]);
    masked_by(builder, &shaped)
}

pub(crate) fn combined_mask(builder: &mut Builder, left: &str, right: &str) -> String {
    binary(builder, "Add", left, right)
}

pub(crate) fn tiled(builder: &mut Builder, input: &str, repeats: &[i64]) -> String {
    let repeats_name = vector_i64(builder, "repeats", repeats);
    builder.operator("Tile", &[input, &repeats_name], Vec::new())
}

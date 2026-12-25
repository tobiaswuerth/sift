use sift_model::published_layout::LayoutShape;

use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::layout::net::{Convolving, convolved};
use crate::pack::ops::{
    SliceSpan, best_place, binary, cast_float, cast_half, concat_values, reduce_max, reduce_sum, reshaped, scalar_f32,
    shape_of, shape_part, shared_out, sliced_last, sliced_span, unary, unsqueeze, vector_i64,
};

const WARP: &str = "deform_head";
const WARP_QUARTERS: usize = 4;
const WARP_RESTS: usize = 2;
const QUARTER_TURN: f32 = 90.0;
const EIGHTH_TURN: f32 = 45.0;
const HALF_TURN: f32 = 180.0;
const FULL_TURN: f32 = 360.0;
const WARP_DILATIONS: [usize; 3] = [1, 2, 4];

fn whole(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn real(value: usize) -> f32 {
    f32::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn placed(builder: &mut Builder, level: &str, side: usize) -> Result<String, PackFault> {
    let step = |place: usize| -1.0 + 2.0 * real(place) / real(side.saturating_sub(1).max(1));
    let across = (0..side).flat_map(|_row| (0..side).map(step));
    let down = (0..side).flat_map(|row| (0..side).map(move |_column| step(row)));
    let both: Vec<f32> = across.chain(down).collect();
    let wide = u64::try_from(side).unwrap_or(u64::MAX);
    let table = builder.constant_float("warp_places", vec![1, 2, wide, wide], &both)?;
    let shape = shape_of(builder, level);
    let batch = shape_part(builder, &shape, 0);
    let rest = vector_i64(builder, "warp_table", &[2, whole(side), whole(side)]);
    let wanted = concat_values(builder, &[batch, rest], 0);
    let spread = binary(builder, "Expand", &table, &wanted);
    Ok(concat_values(builder, &[level.to_owned(), spread], 1))
}

fn body(builder: &mut Builder, input: &str) -> Result<String, PackFault> {
    let mut held = input.to_owned();
    for (place, dilation) in WARP_DILATIONS.iter().enumerate() {
        let key = format!("{WARP}.body.{}", place.saturating_mul(2));
        let (weight, bias) =
            (builder.weight_body(&format!("{key}.weight"))?, builder.weight_body(&format!("{key}.bias"))?);
        let how = Convolving { kernel: 3, stride: 1, groups: 1, dilation: *dilation };
        let made = convolved(builder, [&held, &weight], Some(&bias), how);
        held = unary(builder, "Relu", &made);
    }
    let key = format!("{WARP}.body.{}", WARP_DILATIONS.len().saturating_mul(2));
    let (weight, bias) = (builder.weight_body(&format!("{key}.weight"))?, builder.weight_body(&format!("{key}.bias"))?);
    Ok(convolved(builder, [&held, &weight], Some(&bias), Convolving::plain(1)))
}

fn pooled(builder: &mut Builder, maps: &str) -> String {
    let lined = vector_i64(builder, "warp_lined", &[0, 0, -1]);
    let lined = reshaped(builder, maps, &lined);
    let (none, first, end) = (
        vector_i64(builder, "none", &[0]),
        vector_i64(builder, "first", &[1]),
        vector_i64(builder, "end", &[i64::MAX]),
    );
    let heed = sliced_span(builder, &lined, &SliceSpan { from: &none, until: &first, axis: 1 });
    let heed = shared_out(builder, &heed);
    let rest = sliced_span(builder, &lined, &SliceSpan { from: &first, until: &end, axis: 1 });
    let weighed = binary(builder, "Mul", &rest, &heed);
    reduce_sum(builder, &weighed, &[-1], 0)
}

fn bent(builder: &mut Builder, logits: &str) -> Result<String, PackFault> {
    let centres = builder.weight_body(&format!("{WARP}.bin_centers"))?;
    let shares = shared_out(builder, logits);
    let weighed = binary(builder, "Mul", &shares, &centres);
    Ok(reduce_sum(builder, &weighed, &[-1], 1))
}

fn rolled(builder: &mut Builder, quarter: &str, rest: &str) -> Result<String, PackFault> {
    let (quarters, eighths) =
        (scalar_f32(builder, "quarter", QUARTER_TURN)?, scalar_f32(builder, "eighth", EIGHTH_TURN)?);
    let (half, full) = (scalar_f32(builder, "half", HALF_TURN)?, scalar_f32(builder, "full", FULL_TURN)?);
    let coarse = binary(builder, "Mul", quarter, &quarters);
    let fine = binary(builder, "Mul", rest, &eighths);
    let turned = binary(builder, "Add", &coarse, &fine);
    let shifted = binary(builder, "Add", &turned, &half);
    let rounds = binary(builder, "Div", &shifted, &full);
    let rounds = unary(builder, "Floor", &rounds);
    let whole_rounds = binary(builder, "Mul", &rounds, &full);
    let within = binary(builder, "Sub", &shifted, &whole_rounds);
    Ok(binary(builder, "Sub", &within, &half))
}

pub(crate) fn warped(builder: &mut Builder, level: &str, shape: &LayoutShape) -> Result<String, PackFault> {
    let stride = shape.strides.get(1).copied().unwrap_or(1);
    let fed = placed(builder, level, shape.side.checked_div(stride).unwrap_or(0))?;
    let maps = body(builder, &fed)?;
    let numbers = pooled(builder, &maps);
    let (quarters, rests, bins) = (whole(WARP_QUARTERS), whole(WARP_RESTS), whole(shape.warp_bins));
    let quads = sliced_last(builder, &numbers, 0, quarters);
    let fine = quarters.saturating_add(rests);
    let roll_rest = sliced_last(builder, &numbers, quarters, quarters.saturating_add(1));
    let shear_rest = sliced_last(builder, &numbers, quarters.saturating_add(1), fine);
    let across = sliced_last(builder, &numbers, fine, fine.saturating_add(bins));
    let down = sliced_last(builder, &numbers, fine.saturating_add(bins), fine.saturating_add(bins.saturating_mul(2)));
    let shares = shared_out(builder, &quads);
    let quarter = best_place(builder, &shares);
    let quarter = cast_float(builder, &quarter);
    let quarter = if builder.precision().is_half() { cast_half(builder, &quarter) } else { quarter };
    let quarter = unsqueeze(builder, &quarter, &[-1]);
    let roll = rolled(builder, &quarter, &roll_rest)?;
    let sure = reduce_max(builder, &shares);
    let sure = unsqueeze(builder, &sure, &[-1]);
    let eighth = scalar_f32(builder, "eighth", EIGHTH_TURN)?;
    let shear = binary(builder, "Mul", &shear_rest, &eighth);
    let (bent_across, bent_down) = (bent(builder, &across)?, bent(builder, &down)?);
    Ok(concat_values(builder, &[roll, sure, shear, bent_across, bent_down], 1))
}

use sift_model::published_layout::LayoutShape;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, integer};
use crate::pack::layout::net::{Convolving, Heads, biased, conv_normed, evened, self_attended};
use crate::pack::maths::{cosine, power, sine};
use crate::pack::ops::{binary, concat_values, gelu_erf, reshaped, silu, transposed, vector_i64, vector_wide};
use crate::pack::precision::narrowed;
use sift_model::onnx::{Attribute, Setting};

const FUSER: &str = "encoder";
const ATTENDING: &str = "encoder.encoder.0.layers.0";
const CSP_REPEATS: usize = 3;
const TABLE_BASE: f64 = 10_000.0;
const TABLE_QUARTERS: usize = 4;

fn whole(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn real(value: usize) -> f64 {
    f64::from(u16::try_from(value).unwrap_or(u16::MAX))
}

fn fused(builder: &mut Builder, input: &str, key: &str, how: Convolving) -> Result<String, PackFault> {
    let [kernel, norm] = [format!("{key}.conv.weight"), format!("{key}.norm")];
    conv_normed(builder, input, [&kernel, &norm], how)
}

fn lit(builder: &mut Builder, input: &str, key: &str, how: Convolving) -> Result<String, PackFault> {
    let made = fused(builder, input, key, how)?;
    Ok(silu(builder, &made))
}

pub(crate) fn projected(builder: &mut Builder, levels: &[String], part: &str) -> Result<Vec<String>, PackFault> {
    let one = |(number, level): (usize, &String)| {
        let [kernel, norm] = [format!("{part}.{number}.0.weight"), format!("{part}.{number}.1")];
        conv_normed(builder, level, [&kernel, &norm], Convolving::plain(1))
    };
    levels.iter().enumerate().map(one).collect()
}

fn place_table(side: usize, hidden: usize) -> Vec<f32> {
    let quarter = hidden.div_euclid(TABLE_QUARTERS);
    let rate = |turn: usize| power(TABLE_BASE, -real(turn) / real(quarter.max(1)));
    let waves = |place: usize| {
        let sines = (0..quarter).map(move |turn| narrowed(sine(real(place) * rate(turn))));
        sines.chain((0..quarter).map(move |turn| narrowed(cosine(real(place) * rate(turn)))))
    };
    let cells = (0..side).flat_map(|row| (0..side).map(move |column| (row, column)));
    cells.flat_map(|(row, column)| waves(row).chain(waves(column))).collect()
}

fn attended(builder: &mut Builder, level: &str, side: usize, shape: &LayoutShape) -> Result<String, PackFault> {
    let hidden = shape.hidden;
    let flat = vector_i64(builder, "flat", &[0, whole(hidden), -1]);
    let rows = reshaped(builder, level, &flat);
    let tokens = transposed(builder, &rows, &[0, 2, 1]);
    let cells = side.saturating_mul(side);
    let table =
        builder.constant_float("places", vec![1, whole_u(cells), whole_u(hidden)], &place_table(side, hidden))?;
    let placed = binary(builder, "Add", &tokens, &table);
    let heads = Heads { count: shape.heads, hidden };
    let mixed = self_attended(builder, [&tokens, &placed], &format!("{ATTENDING}.self_attn"), heads)?;
    let after_mixed = binary(builder, "Add", &tokens, &mixed);
    let first = evened(builder, &after_mixed, &format!("{ATTENDING}.self_attn_layer_norm"))?;
    let widened = biased(builder, &first, &format!("{ATTENDING}.fc1"))?;
    let active = gelu_erf(builder, &widened);
    let fed = biased(builder, &active, &format!("{ATTENDING}.fc2"))?;
    let after_fed = binary(builder, "Add", &first, &fed);
    let second = evened(builder, &after_fed, &format!("{ATTENDING}.final_layer_norm"))?;
    let back = transposed(builder, &second, &[0, 2, 1]);
    let square = vector_i64(builder, "square", &[0, whole(hidden), whole(side), whole(side)]);
    Ok(reshaped(builder, &back, &square))
}

fn whole_u(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

fn doubled(builder: &mut Builder, input: &str) -> String {
    let scales = vector_wide(builder, "twice", &[1.0, 1.0, 2.0, 2.0]);
    let text = |name: &str, value: &str| Attribute { name: name.to_owned(), setting: Setting::Text(value.to_owned()) };
    let attributes = vec![
        text("mode", "nearest"),
        text("coordinate_transformation_mode", "asymmetric"),
        text("nearest_mode", "floor"),
        integer("exclude_outside", 0),
    ];
    builder.operator("Resize", &[input, "", &scales], attributes)
}

fn csp(builder: &mut Builder, input: &str, key: &str) -> Result<String, PackFault> {
    let mut held = lit(builder, input, &format!("{key}.conv1"), Convolving::plain(1))?;
    for number in 0..CSP_REPEATS {
        let part = format!("{key}.bottlenecks.{number}");
        let wide = fused(builder, &held, &format!("{part}.conv1"), Convolving::plain(3))?;
        let thin = fused(builder, &held, &format!("{part}.conv2"), Convolving::plain(1))?;
        let both = binary(builder, "Add", &wide, &thin);
        held = silu(builder, &both);
    }
    let beside = lit(builder, input, &format!("{key}.conv2"), Convolving::plain(1))?;
    Ok(binary(builder, "Add", &held, &beside))
}

pub(crate) fn pyramid(builder: &mut Builder, levels: &[String], shape: &LayoutShape) -> Result<Vec<String>, PackFault> {
    let deepest = shape.side.checked_div(shape.strides.last().copied().unwrap_or(1)).unwrap_or(0);
    let Some((last, shallower)) = levels.split_last() else { return Ok(Vec::new()) };
    let mut top = attended(builder, last, deepest, shape)?;
    let mut laterals = Vec::with_capacity(shallower.len());
    for (number, level) in shallower.iter().rev().enumerate() {
        let lateral = lit(builder, &top, &format!("{FUSER}.lateral_convs.{number}"), Convolving::plain(1))?;
        let raised = doubled(builder, &lateral);
        let both = concat_values(builder, &[raised, level.clone()], 1);
        top = csp(builder, &both, &format!("{FUSER}.fpn_blocks.{number}"))?;
        laterals.push(lateral);
    }
    let mut outs = vec![top.clone()];
    for (number, lateral) in laterals.iter().rev().enumerate() {
        let lowered = lit(builder, &top, &format!("{FUSER}.downsample_convs.{number}"), Convolving::striding(3, 2))?;
        let both = concat_values(builder, &[lowered, lateral.clone()], 1);
        top = csp(builder, &both, &format!("{FUSER}.pan_blocks.{number}"))?;
        outs.push(top.clone());
    }
    Ok(outs)
}

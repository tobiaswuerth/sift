use sift_core::num::wide;

use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::maths::{cosine, power, sine};
use crate::pack::ops::{binary, concat_values, shape_of, shape_part, sliced_last, sliced_until, tensor_f32, unsqueeze};
use crate::pack::precision::narrowed;

pub(crate) struct Turning {
    pub(crate) cos: String,
    pub(crate) sin: String,
}

struct Values {
    cos: Vec<f32>,
    sin: Vec<f32>,
}

pub(crate) fn turning_tables(
    builder: &mut Builder,
    most: usize,
    width: usize,
    theta: f64,
) -> Result<Turning, PackFault> {
    let values = turning_values(most, width, theta);
    let dims = vec![wide(most), wide(width)];
    let cos = tensor_f32(builder, "cos", dims.clone(), &values.cos)?;
    let sin = tensor_f32(builder, "sin", dims, &values.sin)?;
    Ok(Turning { cos, sin })
}

fn turning_values(most: usize, width: usize, theta: f64) -> Values {
    let half = width.div_euclid(2);
    let mut values = Values { cos: Vec::new(), sin: Vec::new() };
    for place in 0..most {
        let position = number(place);
        let angles: Vec<f64> = (0..half).map(|turn| turning_angle(position, turn, width, theta)).collect();
        values.cos.extend(angles.iter().map(|angle| narrowed(cosine(*angle))));
        values.cos.extend(angles.iter().map(|angle| narrowed(cosine(*angle))));
        values.sin.extend(angles.iter().map(|angle| narrowed(-sine(*angle))));
        values.sin.extend(angles.iter().map(|angle| narrowed(sine(*angle))));
    }
    values
}

fn turning_angle(position: f64, turn: usize, width: usize, theta: f64) -> f64 {
    position / power(theta, number(turn.saturating_mul(2)) / number(width))
}

fn number(value: usize) -> f64 {
    f64::from(u32::try_from(value).unwrap_or(u32::MAX))
}

pub(crate) fn turns(builder: &mut Builder, input: &str, tables: &Turning, width: usize) -> String {
    let shape = shape_of(builder, input);
    let length = shape_part(builder, &shape, 2);
    let cos = sliced_until(builder, &tables.cos, &length);
    let sin = sliced_until(builder, &tables.sin, &length);
    let cos = unsqueeze(builder, &cos, &[0, 1]);
    let sin = unsqueeze(builder, &sin, &[0, 1]);
    let half = i64::try_from(width.checked_div(2).unwrap_or(0)).unwrap_or(0);
    let full = i64::try_from(width).unwrap_or(i64::MAX);
    let first = sliced_last(builder, input, 0, half);
    let second = sliced_last(builder, input, half, full);
    let swapped = concat_values(builder, &[second, first], -1);
    let direct = binary(builder, "Mul", input, &cos);
    let crossed = binary(builder, "Mul", &swapped, &sin);
    binary(builder, "Add", &direct, &crossed)
}

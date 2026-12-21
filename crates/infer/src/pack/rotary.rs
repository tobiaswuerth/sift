use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::ops::{binary, concat_values, shape_of, shape_part, sliced_last, sliced_until, tensor_f32, unsqueeze};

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
    let turned = width.checked_div(2).unwrap_or(0).max(1).saturating_mul(2);
    let dims = vec![u64::try_from(most).unwrap_or(u64::MAX), u64::try_from(turned).unwrap_or(u64::MAX)];
    let cos = tensor_f32(builder, "cos", dims.clone(), &values.cos)?;
    let sin = tensor_f32(builder, "sin", dims, &values.sin)?;
    Ok(Turning { cos, sin })
}

fn turning_values(most: usize, width: usize, theta: f64) -> Values {
    let half = width.checked_div(2).unwrap_or(0).max(1);
    let doubled = half.saturating_mul(2);
    let mut values = Values { cos: Vec::new(), sin: Vec::new() };
    for place in 0..most {
        let position = number(place);
        let angles: Vec<f64> = (0..half).map(|turn| turning_angle(position, turn, doubled, theta)).collect();
        values.cos.extend(angles.iter().map(|angle| narrowed(angle.cos())));
        values.cos.extend(angles.iter().map(|angle| narrowed(angle.cos())));
        values.sin.extend(angles.iter().map(|angle| narrowed(-angle.sin())));
        values.sin.extend(angles.iter().map(|angle| narrowed(angle.sin())));
    }
    values
}

fn turning_angle(position: f64, turn: usize, doubled: usize, theta: f64) -> f64 {
    position / theta.powf(number(turn.saturating_mul(2)) / number(doubled))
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

fn narrowed(value: f64) -> f32 {
    if value.is_nan() {
        return f32::NAN;
    }
    let bits = value.to_bits();
    let sign = u32::try_from((bits >> 32) & 0x8000_0000).unwrap_or(0);
    let exponent = i32::try_from((bits >> 52) & 0x7ff).unwrap_or(0);
    let mantissa = bits & 0x000f_ffff_ffff_ffff;
    if exponent == 0 && mantissa == 0 {
        return f32::from_bits(sign);
    }
    let combined = exponent.saturating_sub(1023).saturating_add(127);
    if combined <= 0 {
        return f32::from_bits(sign);
    }
    let high = u32::try_from(mantissa >> 29).unwrap_or(0);
    let rounded = high.saturating_add(u32::from(rounds_up(mantissa)));
    let carried = rounded >= (1_u32 << 23);
    let field = if carried { combined.saturating_add(1) } else { combined };
    let bits_out = if carried { 0 } else { rounded };
    f32::from_bits(sign | (u32::try_from(field).unwrap_or(0) << 23) | bits_out)
}

const fn rounds_up(mantissa: u64) -> bool {
    let low = mantissa & ((1_u64 << 29) - 1);
    let halfway = 1_u64 << 28;
    let high = mantissa >> 29;
    low > halfway || (low == halfway && (high & 1) == 1)
}

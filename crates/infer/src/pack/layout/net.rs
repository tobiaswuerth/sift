use crate::pack::PackFault;
use crate::pack::graph::{Builder, integer};
use crate::pack::ops::{binary, integers, layer_norm, linear, scalar_f32, transposed, unary, vector_i64};
use crate::pack::shapes::{headed, joined};

const NORM_PARTS: [&str; 4] = ["weight", "bias", "running_mean", "running_var"];
const PICTURE_AXES: usize = 4;
const LAYOUT_EPS: f32 = 1.0e-5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Convolving {
    pub(crate) kernel: usize,
    pub(crate) stride: usize,
    pub(crate) groups: usize,
    pub(crate) dilation: usize,
}

impl Convolving {
    pub(crate) const fn plain(kernel: usize) -> Self {
        Self { kernel, stride: 1, groups: 1, dilation: 1 }
    }

    pub(crate) const fn striding(kernel: usize, stride: usize) -> Self {
        Self { kernel, stride, groups: 1, dilation: 1 }
    }
}

fn whole(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

pub(crate) fn convolved(builder: &mut Builder, given: [&str; 2], bias: Option<&str>, how: Convolving) -> String {
    let [input, weight] = given;
    let pad = whole(how.kernel.saturating_sub(1).div_euclid(2).saturating_mul(how.dilation));
    let (kernel, stride, dilation) = (whole(how.kernel), whole(how.stride), whole(how.dilation));
    let attributes = vec![
        integers("kernel_shape", vec![kernel, kernel]),
        integers("strides", vec![stride, stride]),
        integers("pads", vec![pad; PICTURE_AXES]),
        integers("dilations", vec![dilation, dilation]),
        integer("group", whole(how.groups)),
    ];
    let inputs: Vec<&str> = [input, weight].into_iter().chain(bias).collect();
    builder.operator("Conv", &inputs, attributes)
}

pub(crate) fn normed(builder: &mut Builder, input: &str, part: &str) -> Result<String, PackFault> {
    let mut inputs = vec![input.to_owned()];
    for piece in NORM_PARTS {
        inputs.push(builder.weight_body(&format!("{part}.{piece}"))?);
    }
    let named: Vec<&str> = inputs.iter().map(String::as_str).collect();
    Ok(builder.operator("BatchNormalization", &named, Vec::new()))
}

pub(crate) fn edge_padded(builder: &mut Builder, input: &str) -> String {
    let pads = vector_i64(builder, "edge", &[0, 0, 0, 0, 0, 0, 1, 1]);
    binary(builder, "Pad", input, &pads)
}

pub(crate) fn pooled(builder: &mut Builder, input: &str) -> String {
    let attributes =
        vec![integers("kernel_shape", vec![2, 2]), integers("strides", vec![1, 1]), integer("ceil_mode", 1)];
    builder.operator("MaxPool", &[input], attributes)
}

pub(crate) fn conv_normed(
    builder: &mut Builder,
    input: &str,
    names: [&str; 2],
    how: Convolving,
) -> Result<String, PackFault> {
    let [kernel, norm] = names;
    let weight = builder.weight_body(kernel)?;
    let made = convolved(builder, [input, &weight], None, how);
    normed(builder, &made, norm)
}

pub(crate) fn biased(builder: &mut Builder, input: &str, part: &str) -> Result<String, PackFault> {
    let weight = builder.weight_body(&format!("{part}.weight"))?;
    let bias = builder.weight_body(&format!("{part}.bias"))?;
    let made = linear(builder, input, &weight);
    Ok(binary(builder, "Add", &made, &bias))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Heads {
    pub(crate) count: usize,
    pub(crate) hidden: usize,
}

pub(crate) fn self_attended(
    builder: &mut Builder,
    given: [&str; 2],
    key: &str,
    heads: Heads,
) -> Result<String, PackFault> {
    let [input, placed] = given;
    let each = heads.hidden.checked_div(heads.count).unwrap_or(0);
    let split = |graph: &mut Builder, from: &str, part: &str| -> Result<String, PackFault> {
        let made = biased(graph, from, &format!("{key}.{part}"))?;
        Ok(headed(graph, &made, heads.count, each))
    };
    let query = split(builder, placed, "q_proj")?;
    let keys = split(builder, placed, "k_proj")?;
    let values = split(builder, input, "v_proj")?;
    let size = f32::from(u16::try_from(each).unwrap_or(u16::MAX));
    let scale = scalar_f32(builder, "attention_scale", size.sqrt().recip())?;
    let scaled = binary(builder, "Mul", &query, &scale);
    let turned = transposed(builder, &keys, &[0, 1, 3, 2]);
    let scores = binary(builder, "MatMul", &scaled, &turned);
    let shares = builder.operator("Softmax", &[&scores], vec![integer("axis", -1)]);
    let mixed = binary(builder, "MatMul", &shares, &values);
    let whole_width = joined(builder, &mixed, heads.hidden);
    biased(builder, &whole_width, &format!("{key}.out_proj"))
}

pub(crate) fn mlp(builder: &mut Builder, input: &str, key: &str, count: usize) -> Result<String, PackFault> {
    let mut held = input.to_owned();
    for number in 0..count {
        held = biased(builder, &held, &format!("{key}.layers.{number}"))?;
        if number.saturating_add(1) < count {
            held = unary(builder, "Relu", &held);
        }
    }
    Ok(held)
}

pub(crate) fn evened(builder: &mut Builder, input: &str, part: &str) -> Result<String, PackFault> {
    let weight = builder.weight_body(&format!("{part}.weight"))?;
    let bias = builder.weight_body(&format!("{part}.bias"))?;
    Ok(layer_norm(builder, input, &weight, &bias, LAYOUT_EPS))
}

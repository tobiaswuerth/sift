use sift_model::onnx::{Attribute, Element, Setting};

use crate::pack::PackFault;
use crate::pack::graph::{Builder, integer};
use crate::pack::maths::square_root;
use crate::pack::precision::halved;
use crate::pack::weights::STREAM_DIVISOR;

const CAST_FLOAT: i64 = 1;
const CAST_HALF: i64 = 10;
const NORM_SCALE: f32 = STREAM_DIVISOR * STREAM_DIVISOR;
const GELU_CUBE: f32 = 0.044_715;
const GELU_RISE: f32 = 0.797_884_6;

pub(crate) type WeightOf = fn(&mut Builder, &str) -> Result<String, PackFault>;

pub(crate) fn biased_by(
    builder: &mut Builder,
    input: &str,
    part: &str,
    weighed: WeightOf,
) -> Result<String, PackFault> {
    let weight = weighed(builder, &format!("{part}.weight"))?;
    let bias = weighed(builder, &format!("{part}.bias"))?;
    let made = linear(builder, input, &weight);
    Ok(binary(builder, "Add", &made, &bias))
}

pub(crate) fn integers(name: &str, values: Vec<i64>) -> Attribute {
    Attribute { name: name.to_owned(), setting: Setting::Ints(values) }
}

pub(crate) fn scalar_i64(builder: &mut Builder, purpose: &str, value: i64) -> String {
    builder.constant(purpose, Element::Int64, Vec::new(), value.to_le_bytes().to_vec())
}

pub(crate) fn vector_i64(builder: &mut Builder, purpose: &str, values: &[i64]) -> String {
    let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    vector_bytes(builder, purpose, Element::Int64, values.len(), bytes)
}

pub(crate) fn scalar_f32(builder: &mut Builder, purpose: &str, value: f32) -> Result<String, PackFault> {
    builder.constant_float(purpose, Vec::new(), &[value])
}

pub(crate) fn vector_f32(builder: &mut Builder, purpose: &str, values: &[f32]) -> Result<String, PackFault> {
    let length = u64::try_from(values.len()).unwrap_or(u64::MAX);
    builder.constant_float(purpose, vec![length], values)
}

pub(crate) fn scalar_wide(builder: &mut Builder, purpose: &str, value: f32) -> String {
    builder.constant(purpose, Element::Float, Vec::new(), value.to_le_bytes().to_vec())
}

fn vector_bytes(builder: &mut Builder, purpose: &str, element: Element, count: usize, bytes: Vec<u8>) -> String {
    let length = u64::try_from(count).unwrap_or(u64::MAX);
    builder.constant(purpose, element, vec![length], bytes)
}

pub(crate) fn zeros_wide(builder: &mut Builder, purpose: &str, count: usize) -> String {
    let bytes = vec![0u8; count.saturating_mul(4)];
    vector_bytes(builder, purpose, Element::Float, count, bytes)
}

pub(crate) fn tensor_f32(
    builder: &mut Builder,
    purpose: &str,
    dims: Vec<u64>,
    values: &[f32],
) -> Result<String, PackFault> {
    builder.constant_float(purpose, dims, values)
}

pub(crate) fn unary(builder: &mut Builder, operator: &str, input: &str) -> String {
    builder.operator(operator, &[input], Vec::new())
}

pub(crate) fn binary(builder: &mut Builder, operator: &str, left: &str, right: &str) -> String {
    builder.operator(operator, &[left, right], Vec::new())
}

pub(crate) fn shape_of(builder: &mut Builder, input: &str) -> String {
    unary(builder, "Shape", input)
}

pub(crate) fn shape_scalar(builder: &mut Builder, shape: &str, index: i64) -> String {
    let at = scalar_i64(builder, "shape_index", index);
    builder.operator("Gather", &[shape, &at], vec![integer("axis", 0)])
}

pub(crate) fn shape_part(builder: &mut Builder, shape: &str, index: i64) -> String {
    let at = vector_i64(builder, "shape_part", &[index]);
    builder.operator("Gather", &[shape, &at], vec![integer("axis", 0)])
}

pub(crate) fn concat_values(builder: &mut Builder, parts: &[String], axis: i64) -> String {
    let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
    builder.operator("Concat", &refs, vec![integer("axis", axis)])
}

pub(crate) fn unsqueeze(builder: &mut Builder, input: &str, axes: &[i64]) -> String {
    let axes_name = vector_i64(builder, "axes", axes);
    builder.operator("Unsqueeze", &[input, &axes_name], Vec::new())
}

pub(crate) fn reshaped(builder: &mut Builder, input: &str, shape: &str) -> String {
    builder.operator("Reshape", &[input, shape], Vec::new())
}

pub(crate) fn transposed(builder: &mut Builder, input: &str, perm: &[i64]) -> String {
    builder.operator("Transpose", &[input], vec![integers("perm", perm.to_vec())])
}

pub(crate) fn turned(builder: &mut Builder, weight: &str) -> String {
    transposed(builder, weight, &[1, 0])
}

pub(crate) fn range_values(builder: &mut Builder, start: &str, limit: &str, step: &str) -> String {
    builder.operator("Range", &[start, limit, step], Vec::new())
}

pub(crate) fn chosen(builder: &mut Builder, condition: &str, when_true: &str, when_false: &str) -> String {
    builder.operator("Where", &[condition, when_true, when_false], Vec::new())
}

pub(crate) fn cast_to(builder: &mut Builder, input: &str, to: i64) -> String {
    builder.operator("Cast", &[input], vec![integer("to", to)])
}

pub(crate) fn cast_float(builder: &mut Builder, input: &str) -> String {
    cast_to(builder, input, CAST_FLOAT)
}

pub(crate) fn cast_half(builder: &mut Builder, input: &str) -> String {
    cast_to(builder, input, CAST_HALF)
}

pub(crate) fn widened(builder: &mut Builder, input: &str) -> String {
    if builder.precision().is_half() { cast_float(builder, input) } else { input.to_owned() }
}

pub(crate) fn precise<const INPUTS: usize>(
    builder: &mut Builder,
    inputs: [&str; INPUTS],
    operation: impl FnOnce(&mut Builder, [String; INPUTS]) -> String,
) -> String {
    let wide = inputs.map(|input| widened(builder, input));
    let result = operation(builder, wide);
    if builder.precision().is_half() { cast_half(builder, &result) } else { result }
}

pub(crate) fn reduce_mean(builder: &mut Builder, input: &str, axes: &[i64], keepdims: i64) -> String {
    builder.operator("ReduceMean", &[input], vec![integers("axes", axes.to_vec()), integer("keepdims", keepdims)])
}

pub(crate) fn reduce_norm(builder: &mut Builder, input: &str, axes: &[i64], keepdims: i64) -> String {
    builder.operator("ReduceL2", &[input], vec![integers("axes", axes.to_vec()), integer("keepdims", keepdims)])
}

pub(crate) fn reduce_sum(builder: &mut Builder, input: &str, axes: &[i64], keepdims: i64) -> String {
    let axes_name = vector_i64(builder, "axes", axes);
    builder.operator("ReduceSum", &[input, &axes_name], vec![integer("keepdims", keepdims)])
}

pub(crate) fn linear(builder: &mut Builder, input: &str, weight: &str) -> String {
    let held = turned(builder, weight);
    binary(builder, "MatMul", input, &held)
}

pub(crate) fn stream_eps(builder: &Builder, eps: f32) -> Result<f32, PackFault> {
    if !builder.precision().is_half() {
        return Ok(eps);
    }
    let scaled = eps / NORM_SCALE;
    let steepest = square_root(scaled).recip();
    halved(steepest).map(|_| scaled).ok_or_else(|| PackFault::HalfOverflow(String::from("the norm's epsilon")))
}

#[derive(Clone, Copy)]
pub(crate) enum FedBy {
    Half,
    Quarter,
}

impl FedBy {
    const fn factors(self) -> [f32; 2] {
        match self {
            Self::Half => [0.5, 2.0],
            Self::Quarter => [0.25, 4.0],
        }
    }
}

pub(crate) struct StreamNorm {
    divided: String,
    weight: String,
    pub(crate) whole: String,
}

impl StreamNorm {
    pub(crate) fn of(builder: &mut Builder, input: &str, weight: &str, eps: f32) -> Self {
        let divided = if builder.precision().is_half() {
            lean_divided(builder, input, eps)
        } else {
            divided_by_root(builder, input, eps)
        };
        let whole = binary(builder, "Mul", &divided, weight);
        Self { divided, weight: weight.to_owned(), whole }
    }

    pub(crate) fn linear(&self, builder: &mut Builder, weight: &str, by: FedBy) -> Result<String, PackFault> {
        if !builder.precision().is_half() {
            return Ok(linear(builder, &self.whole, weight));
        }
        let [less, more] = by.factors();
        let lessened = scalar_f32(builder, "fed_less", less)?;
        let lesser = binary(builder, "Mul", &self.weight, &lessened);
        let fed = binary(builder, "Mul", &self.divided, &lesser);
        let made = linear(builder, &fed, weight);
        let raised = scalar_f32(builder, "fed_more", more)?;
        Ok(binary(builder, "Mul", &made, &raised))
    }
}

pub(crate) fn rms_norm(builder: &mut Builder, input: &str, weight: &str, eps: f32) -> String {
    StreamNorm::of(builder, input, weight, eps).whole
}

fn divided_by_root(builder: &mut Builder, input: &str, eps: f32) -> String {
    let squared = binary(builder, "Mul", input, input);
    let mean = reduce_mean(builder, &squared, &[-1], 1);
    let eps_name = scalar_wide(builder, "eps", eps);
    let shifted = binary(builder, "Add", &mean, &eps_name);
    let root = unary(builder, "Sqrt", &shifted);
    binary(builder, "Div", input, &root)
}

fn lean_divided(builder: &mut Builder, input: &str, eps: f32) -> String {
    let wide = cast_float(builder, input);
    let squared = binary(builder, "Mul", &wide, &wide);
    let mean = reduce_mean(builder, &squared, &[-1], 1);
    let eps_name = scalar_wide(builder, "eps", eps);
    let shifted = binary(builder, "Add", &mean, &eps_name);
    let root = unary(builder, "Sqrt", &shifted);
    let reciprocal = unary(builder, "Reciprocal", &root);
    let factor = cast_half(builder, &reciprocal);
    binary(builder, "Mul", input, &factor)
}

pub(crate) fn layer_norm(builder: &mut Builder, input: &str, weight: &str, bias: &str, eps: f32) -> String {
    precise(builder, [input, weight, bias], |builder, [input, weight, bias]| {
        layer_norm_wide(builder, &input, &weight, &bias, eps)
    })
}

pub(crate) fn layer_norm_wide(builder: &mut Builder, input: &str, weight: &str, bias: &str, eps: f32) -> String {
    let mean = reduce_mean(builder, input, &[-1], 1);
    let centred = binary(builder, "Sub", input, &mean);
    let squared = binary(builder, "Mul", &centred, &centred);
    let variance = reduce_mean(builder, &squared, &[-1], 1);
    let eps_name = scalar_wide(builder, "eps", eps);
    let shifted = binary(builder, "Add", &variance, &eps_name);
    let root = unary(builder, "Sqrt", &shifted);
    let divided = binary(builder, "Div", &centred, &root);
    let scaled = binary(builder, "Mul", &divided, weight);
    binary(builder, "Add", &scaled, bias)
}

pub(crate) fn gelu_erf(builder: &mut Builder, input: &str) -> String {
    precise(builder, [input], |builder, [input]| gelu_erf_wide(builder, &input))
}

pub(crate) fn gelu_erf_wide(builder: &mut Builder, input: &str) -> String {
    let inv = scalar_wide(builder, "gelu_inv", std::f32::consts::FRAC_1_SQRT_2);
    let scaled = binary(builder, "Mul", input, &inv);
    let erf = unary(builder, "Erf", &scaled);
    let one = scalar_wide(builder, "gelu_one", 1.0);
    let plus = binary(builder, "Add", &one, &erf);
    let half = scalar_wide(builder, "gelu_half", 0.5);
    let halved = binary(builder, "Mul", input, &half);
    binary(builder, "Mul", &halved, &plus)
}

pub(crate) fn gelu_tanh(builder: &mut Builder, input: &str) -> String {
    precise(builder, [input], |builder, [wide]| {
        let squared = binary(builder, "Mul", &wide, &wide);
        let cubed = binary(builder, "Mul", &squared, &wide);
        let share = scalar_wide(builder, "gelu_cube", GELU_CUBE);
        let bent = binary(builder, "Mul", &cubed, &share);
        let inner = binary(builder, "Add", &wide, &bent);
        let rise = scalar_wide(builder, "gelu_rise", GELU_RISE);
        let risen = binary(builder, "Mul", &inner, &rise);
        let curved = unary(builder, "Tanh", &risen);
        let one = scalar_wide(builder, "gelu_one", 1.0);
        let plus = binary(builder, "Add", &one, &curved);
        let half = scalar_wide(builder, "gelu_half", 0.5);
        let halved = binary(builder, "Mul", &wide, &half);
        binary(builder, "Mul", &halved, &plus)
    })
}

pub(crate) fn silu(builder: &mut Builder, input: &str) -> String {
    let gate = unary(builder, "Sigmoid", input);
    binary(builder, "Mul", input, &gate)
}

pub(crate) struct Attention<'a> {
    pub(crate) query: &'a str,
    pub(crate) key: &'a str,
    pub(crate) value: &'a str,
    pub(crate) mask: &'a str,
}

pub(crate) fn attended(builder: &mut Builder, attention: &Attention<'_>, width: usize) -> Result<String, PackFault> {
    let size = f32::from(u16::try_from(width).unwrap_or(u16::MAX));
    let scale = scalar_f32(builder, "attention_scale", 1.0 / square_root(size))?;
    let scaled = binary(builder, "Mul", attention.query, &scale);
    let key_turned = transposed(builder, attention.key, &[0, 1, 3, 2]);
    let scores = binary(builder, "MatMul", &scaled, &key_turned);
    let scores = binary(builder, "Add", &scores, attention.mask);
    let weights = builder.operator("Softmax", &[&scores], vec![integer("axis", -1)]);
    Ok(binary(builder, "MatMul", &weights, attention.value))
}

pub(crate) fn sliced_last(builder: &mut Builder, input: &str, start: i64, end: i64) -> String {
    let starts = vector_i64(builder, "slice_start", &[start]);
    let ends = vector_i64(builder, "slice_end", &[end]);
    let axes = vector_i64(builder, "slice_axes", &[-1]);
    let steps = vector_i64(builder, "slice_step", &[1]);
    builder.operator("Slice", &[input, &starts, &ends, &axes, &steps], Vec::new())
}

pub(crate) fn vector_wide(builder: &mut Builder, purpose: &str, values: &[f32]) -> String {
    let bytes: Vec<u8> = values.iter().flat_map(|value| value.to_le_bytes()).collect();
    vector_bytes(builder, purpose, Element::Float, values.len(), bytes)
}

pub(crate) fn gathered(builder: &mut Builder, input: &str, picks: &str, axis: i64) -> String {
    builder.operator("Gather", &[input, picks], vec![integer("axis", axis)])
}

pub(crate) fn shared_out(builder: &mut Builder, input: &str) -> String {
    builder.operator("Softmax", &[input], vec![integer("axis", -1)])
}

pub(crate) fn best_place(builder: &mut Builder, input: &str) -> String {
    builder.operator("ArgMax", &[input], vec![integer("axis", -1), integer("keepdims", 0)])
}

pub(crate) fn reduce_max(builder: &mut Builder, input: &str) -> String {
    builder.operator("ReduceMax", &[input], vec![integers("axes", vec![-1]), integer("keepdims", 0)])
}

pub(crate) struct SliceSpan<'a> {
    pub(crate) from: &'a str,
    pub(crate) until: &'a str,
    pub(crate) axis: i64,
}

pub(crate) fn sliced_span(builder: &mut Builder, input: &str, span: &SliceSpan<'_>) -> String {
    let axes = vector_i64(builder, "slice_axes", &[span.axis]);
    builder.operator("Slice", &[input, span.from, span.until, &axes], Vec::new())
}

pub(crate) fn sliced_until(builder: &mut Builder, input: &str, until: &str) -> String {
    let starts = vector_i64(builder, "slice_start", &[0]);
    let axes = vector_i64(builder, "slice_axes", &[0]);
    let steps = vector_i64(builder, "slice_step", &[1]);
    builder.operator("Slice", &[input, &starts, until, &axes, &steps], Vec::new())
}

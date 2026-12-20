use sift_core::num::at;
use sift_model::onnx::ValueInfo;
use sift_model::published::{Published, Recipe};

use crate::pack::PackFault;
use crate::pack::graph::{Builder, vectors_output};
use crate::pack::ops::{binary, gelu_erf, layer_norm, linear, reduce_sum, sliced_last, unary, vector_f32};

pub(crate) fn embedding_output(
    builder: &mut Builder,
    pooled: &str,
    width: u32,
    recipe: &Recipe,
    projected: Option<&str>,
) -> String {
    let widened = projected.map_or_else(|| pooled.to_owned(), |weight| linear(builder, pooled, weight));
    let squashed = if recipe.squashed { unary(builder, "Tanh", &widened) } else { widened };
    let cut = sliced_last(builder, &squashed, 0, i64::from(width));
    let squared = binary(builder, "Mul", &cut, &cut);
    let total = reduce_sum(builder, &squared, &[-1], 1);
    let root = unary(builder, "Sqrt", &total);
    let divided = binary(builder, "Div", &cut, &root);
    builder.output_at(&divided, "vectors")
}

pub(crate) fn ranking_output(
    builder: &mut Builder,
    pooled: &str,
    eps: f32,
    hidden: usize,
) -> Result<String, PackFault> {
    let dense = builder.weight_plain("head.dense.weight")?;
    let scale = builder.weight_plain("head.norm.weight")?;
    let weight = builder.weight_plain("classifier.weight")?;
    let bias = builder.weight_optional("classifier.bias");
    let projected = linear(builder, pooled, &dense);
    let activated = gelu_erf(builder, &projected);
    let zero_bias = vector_f32(builder, "zero_bias", &vec![0.0; hidden]);
    let normed = layer_norm(builder, &activated, &scale, &zero_bias, eps);
    let scores = linear(builder, &normed, &weight);
    let scores = match bias {
        Some(bias) => binary(builder, "Add", &scores, &bias),
        None => scores,
    };
    Ok(builder.output_at(&scores, "scores"))
}

pub(crate) fn output_value(
    builder: &mut Builder,
    pooled: &str,
    width: u32,
    published: &Published,
) -> Result<ValueInfo, PackFault> {
    if published.recipe.ranks {
        let name = ranking_output(builder, pooled, published.shape.eps, published.shape.hidden)?;
        return Ok(vectors_output(&name, 1));
    }
    let projected = if at(published.recipe.pooled) == published.shape.hidden {
        None
    } else {
        Some(builder.weight_plain("linear.weight")?)
    };
    let name = embedding_output(builder, pooled, width, &published.recipe, projected.as_deref());
    Ok(vectors_output(&name, u64::from(width)))
}

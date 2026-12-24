use sift_core::num::at;
use sift_model::onnx::ValueInfo;
use sift_model::published::Published;
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{Builder, output_at, vectors_output};
use crate::pack::ops::{binary, gelu_erf_wide, layer_norm_wide, linear, reduce_norm, sliced_last, widened, zeros_wide};

pub(crate) const PROJECTION_WEIGHT: &str = "linear.weight";

fn projects(published: &Published) -> bool {
    !published.recipe.ranks && at(published.recipe.pooled) != published.shape.hidden
}

pub(crate) fn refuse_unused_projection(published: &Published, layout: &Layout) -> Result<(), PackFault> {
    match layout.tensor(PROJECTION_WEIGHT) {
        Some(left) if !projects(published) => Err(PackFault::Unprojected(left.shape.first().copied().unwrap_or(1))),
        Some(_) | None => Ok(()),
    }
}

pub(crate) fn embedding_output(builder: &mut Builder, pooled: &str, width: u32, projected: Option<&str>) -> String {
    let spread = projected.map_or_else(|| pooled.to_owned(), |weight| linear(builder, pooled, weight));
    let cut = sliced_last(builder, &spread, 0, i64::from(width));
    let wide = widened(builder, &cut);
    let size = reduce_norm(builder, &wide, &[-1], 1);
    let output = binary(builder, "Div", &wide, &size);
    output_at(builder, &output, "vectors")
}

pub(crate) fn ranking_output(
    builder: &mut Builder,
    pooled: &str,
    eps: f32,
    hidden: usize,
) -> Result<String, PackFault> {
    let dense_name = builder.weight_plain("head.dense.weight")?;
    let dense = widened(builder, &dense_name);
    let scale_name = builder.weight_plain("head.norm.weight")?;
    let scale = widened(builder, &scale_name);
    let weight_name = builder.weight_plain("classifier.weight")?;
    if let Some(scores) = builder.rows(&weight_name).filter(|scores| *scores != 1) {
        return Err(PackFault::Labelled(scores));
    }
    let weight = widened(builder, &weight_name);
    let bias_name = builder.weight_optional("classifier.bias");
    let bias = bias_name.map(|bias| widened(builder, &bias));
    let wide = widened(builder, pooled);
    let projected = linear(builder, &wide, &dense);
    let activated = gelu_erf_wide(builder, &projected);
    let zero_bias = zeros_wide(builder, "zero_bias", hidden);
    let normed = layer_norm_wide(builder, &activated, &scale, &zero_bias, eps);
    let scores = linear(builder, &normed, &weight);
    let scores = match bias {
        Some(bias) => binary(builder, "Add", &scores, &bias),
        None => scores,
    };
    Ok(output_at(builder, &scores, "scores"))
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
    let projected = if projects(published) { Some(builder.weight_plain(PROJECTION_WEIGHT)?) } else { None };
    let name = embedding_output(builder, pooled, width, projected.as_deref());
    Ok(vectors_output(&name, u64::from(width)))
}

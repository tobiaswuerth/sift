use sift_model::published_layout::{LAYOUT_LEVELS, LayoutShape, StageShape};

use crate::pack::PackFault;
use crate::pack::graph::Builder;
use crate::pack::layout::net::{Convolving, conv_normed, edge_padded, pooled};
use crate::pack::ops::{binary, concat_values, unary};

const TRUNK: &str = "backbone.model";

fn unit(builder: &mut Builder, input: &str, key: &str, how: Convolving) -> Result<String, PackFault> {
    let [kernel, norm] = [format!("{key}.convolution.weight"), format!("{key}.normalization")];
    conv_normed(builder, input, [&kernel, &norm], how)
}

fn lit(builder: &mut Builder, input: &str, key: &str, how: Convolving) -> Result<String, PackFault> {
    let made = unit(builder, input, key, how)?;
    Ok(unary(builder, "Relu", &made))
}

fn stem(builder: &mut Builder, input: &str) -> Result<String, PackFault> {
    let key = |name: &str| format!("{TRUNK}.embedder.{name}");
    let first = lit(builder, input, &key("stem1"), Convolving::striding(3, 2))?;
    let wide = edge_padded(builder, &first);
    let narrow = lit(builder, &wide, &key("stem2a"), Convolving::plain(2))?;
    let narrow = edge_padded(builder, &narrow);
    let narrow = lit(builder, &narrow, &key("stem2b"), Convolving::plain(2))?;
    let kept = pooled(builder, &wide);
    let both = concat_values(builder, &[kept, narrow], 1);
    let third = lit(builder, &both, &key("stem3"), Convolving::striding(3, 2))?;
    lit(builder, &third, &key("stem4"), Convolving::plain(1))
}

fn layer(builder: &mut Builder, input: &str, key: &str, shape: &StageShape) -> Result<String, PackFault> {
    if !shape.light {
        return lit(builder, input, key, Convolving::plain(shape.kernel));
    }
    let thin = unit(builder, input, &format!("{key}.conv1"), Convolving::plain(1))?;
    let each = Convolving { kernel: shape.kernel, stride: 1, groups: shape.middle, dilation: 1 };
    lit(builder, &thin, &format!("{key}.conv2"), each)
}

fn block(builder: &mut Builder, input: &str, key: &str, shape: &StageShape) -> Result<String, PackFault> {
    let mut parts = vec![input.to_owned()];
    for number in 0..shape.layers {
        let before = parts.last().map_or(input, String::as_str).to_owned();
        parts.push(layer(builder, &before, &format!("{key}.layers.{number}"), shape)?);
    }
    let gathered = concat_values(builder, &parts, 1);
    let half = lit(builder, &gathered, &format!("{key}.aggregation.0"), Convolving::plain(1))?;
    lit(builder, &half, &format!("{key}.aggregation.1"), Convolving::plain(1))
}

fn stage(builder: &mut Builder, input: &str, number: usize, shape: &StageShape) -> Result<String, PackFault> {
    let key = format!("{TRUNK}.encoder.stages.{number}");
    let each = Convolving { kernel: 3, stride: 2, groups: shape.input, dilation: 1 };
    let mut held =
        if shape.downsample { unit(builder, input, &format!("{key}.downsample"), each)? } else { input.to_owned() };
    for place in 0..shape.blocks {
        let made = block(builder, &held, &format!("{key}.blocks.{place}"), shape)?;
        held = if place > 0 { binary(builder, "Add", &made, &held) } else { made };
    }
    Ok(held)
}

pub(crate) fn levels(builder: &mut Builder, input: &str, shape: &LayoutShape) -> Result<Vec<String>, PackFault> {
    let mut held = stem(builder, input)?;
    let mut made = Vec::with_capacity(shape.stages.len());
    for (number, one) in shape.stages.iter().enumerate() {
        held = stage(builder, &held, number, one)?;
        made.push(held.clone());
    }
    let first = made.len().saturating_sub(LAYOUT_LEVELS);
    Ok(made.into_iter().skip(first).collect())
}

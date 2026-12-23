use sift_model::published::Published;
use sift_model::weights::Layout;

use crate::pack::PackFault;
use crate::pack::graph::{self, Builder, Built, PACK_MASK_INPUT, PACK_TOKENS_INPUT};
use crate::pack::ops;
use crate::pack::precision::Precision;
use crate::pack::{masks, output, pooling, shapes};

struct BertDense {
    weight: String,
    bias: String,
}

struct LayerWeights {
    query: BertDense,
    key: String,
    value: String,
    value_bias: String,
    out: String,
    out_bias: String,
    heard_weight: String,
    heard_bias: String,
    wide_weight: String,
    wide_bias: String,
    narrow_weight: String,
    narrow_bias: String,
    last_weight: String,
    last_bias: String,
}

fn dense(builder: &mut Builder, name: &str) -> Result<BertDense, PackFault> {
    let weight = builder.weight_body(&format!("{name}.weight"))?;
    let bias = builder.weight_body(&format!("{name}.bias"))?;
    Ok(BertDense { weight, bias })
}

fn layer_weights(builder: &mut Builder, number: usize) -> Result<LayerWeights, PackFault> {
    let named = |part: &str| format!("encoder.layer.{number}.{part}");
    let query = dense(builder, &named("attention.self.query"))?;
    let key = builder.weight_body(&named("attention.self.key.weight"))?;
    let value = builder.weight_body(&named("attention.self.value.weight"))?;
    let value_bias = builder.weight_body(&named("attention.self.value.bias"))?;
    let out_weight = builder.weight_body(&named("attention.output.dense.weight"))?;
    let out_bias = builder.weight_body(&named("attention.output.dense.bias"))?;
    let heard_weight = builder.weight_body(&named("attention.output.LayerNorm.weight"))?;
    let heard_bias = builder.weight_body(&named("attention.output.LayerNorm.bias"))?;
    let wide_weight = builder.weight_body(&named("intermediate.dense.weight"))?;
    let wide_bias = builder.weight_body(&named("intermediate.dense.bias"))?;
    let narrow_weight = builder.weight_body(&named("output.dense.weight"))?;
    let narrow_bias = builder.weight_body(&named("output.dense.bias"))?;
    let last_weight = builder.weight_body(&named("output.LayerNorm.weight"))?;
    let last_bias = builder.weight_body(&named("output.LayerNorm.bias"))?;
    Ok(LayerWeights {
        query,
        key,
        value,
        value_bias,
        out: out_weight,
        out_bias,
        heard_weight,
        heard_bias,
        wide_weight,
        wide_bias,
        narrow_weight,
        narrow_bias,
        last_weight,
        last_bias,
    })
}

struct BertWriter {
    mask: String,
}

impl BertWriter {
    fn layer(
        &self,
        builder: &mut Builder,
        states: &str,
        number: usize,
        published: &Published,
    ) -> Result<String, PackFault> {
        let loaded = layer_weights(builder, number)?;
        let eps = published.shape.eps;
        let heads = published.shape.heads;
        let inner_dim = published.shape.hidden.checked_div(heads).unwrap_or(1);
        let query = ops::affine(builder, states, &loaded.query.weight, &loaded.query.bias);
        let query = shapes::headed(builder, &query, heads, inner_dim);
        let key = ops::linear(builder, states, &loaded.key);
        let key = shapes::headed(builder, &key, heads, inner_dim);
        let value = ops::linear(builder, states, &loaded.value);
        let value = shapes::headed(builder, &value, heads, inner_dim);
        let heard = ops::attended(
            builder,
            &ops::Attention { query: &query, key: &key, value: &value, mask: &self.mask },
            inner_dim,
        )?;
        let joined = shapes::joined(builder, &heard, heads.saturating_mul(inner_dim));
        let passed = ops::unsqueeze(builder, &loaded.value_bias, &[0]);
        let turned = ops::turned(builder, &loaded.out);
        let projected_bias = ops::binary(builder, "MatMul", &passed, &turned);
        let combined_bias = ops::binary(builder, "Add", &projected_bias, &loaded.out_bias);
        let projected = ops::binary(builder, "MatMul", &joined, &turned);
        let out = ops::binary(builder, "Add", &projected, &combined_bias);
        let residual = ops::binary(builder, "Add", states, &out);
        let middle = ops::layer_norm(builder, &residual, &loaded.heard_weight, &loaded.heard_bias, eps);
        let wide = ops::affine(builder, &middle, &loaded.wide_weight, &loaded.wide_bias);
        let inner = ops::gelu_erf(builder, &wide);
        let narrowed = ops::affine(builder, &inner, &loaded.narrow_weight, &loaded.narrow_bias);
        let summed = ops::binary(builder, "Add", &middle, &narrowed);
        Ok(ops::layer_norm(builder, &summed, &loaded.last_weight, &loaded.last_bias, eps))
    }
}

pub(crate) fn written(published: &Published, layout: Layout, kept: u32) -> Result<Built, PackFault> {
    let shape = &published.shape;
    let mut builder = Builder::new(layout, Precision::Single);
    let word_vectors = graph::token_states(&mut builder, "embeddings.word_embeddings.weight")?;
    let places_weight = builder.weight_body("embeddings.position_embeddings.weight")?;
    let held = builder.weight_shape(&places_weight).and_then(|sides| sides.first().copied()).unwrap_or(0);
    let needed = u64::from(shape.pad).saturating_add(1).saturating_add(u64::from(published.recipe.most_tokens));
    if held < needed {
        return Err(PackFault::Places { held, needed });
    }
    let kinds = builder.weight_body("embeddings.token_type_embeddings.weight")?;
    let first_weight = builder.weight_body("embeddings.LayerNorm.weight")?;
    let first_bias = builder.weight_body("embeddings.LayerNorm.bias")?;
    let places = masks::positions(&mut builder, PACK_MASK_INPUT);
    let columns = ops::unsqueeze(&mut builder, &places, &[0]);
    let lengths = ops::reduce_sum(&mut builder, PACK_MASK_INPUT, &[1], 1);
    let present = ops::binary(&mut builder, "Less", &columns, &lengths);
    let pad = i64::from(shape.pad);
    let shift = ops::scalar_i64(&mut builder, "pad_shift", pad.saturating_add(1));
    let real = ops::binary(&mut builder, "Add", &places, &shift);
    let real = ops::unsqueeze(&mut builder, &real, &[0]);
    let padding = ops::scalar_i64(&mut builder, "pad_position", pad);
    let chosen_places = ops::chosen(&mut builder, &present, &real, &padding);
    let place_vectors = ops::gathered(&mut builder, &places_weight, &chosen_places, 0);
    let kind_index = ops::vector_i64(&mut builder, "kind_index", &[0]);
    let kind_row = ops::gathered(&mut builder, &kinds, &kind_index, 0);
    let kind_vectors = ops::unsqueeze(&mut builder, &kind_row, &[0]);
    let summed = ops::binary(&mut builder, "Add", &word_vectors, &place_vectors);
    let summed = ops::binary(&mut builder, "Add", &summed, &kind_vectors);
    let states = ops::layer_norm(&mut builder, &summed, &first_weight, &first_bias, shape.eps);
    let mask = masks::padding_mask(&mut builder, PACK_MASK_INPUT)?;
    let writer = BertWriter { mask };
    let mut states = states;
    for number in 0..shape.layers {
        states = writer.layer(&mut builder, &states, number, published)?;
    }
    let pooled = pooling::pooled_states(&mut builder, &states, PACK_MASK_INPUT, published.recipe.pooling);
    let output = output::output_value(&mut builder, &pooled, kept, published)?;
    let inputs = vec![graph::tokens_input(PACK_TOKENS_INPUT), graph::tokens_input(PACK_MASK_INPUT)];
    builder.finish(inputs, output)
}

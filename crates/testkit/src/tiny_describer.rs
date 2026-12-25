use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;

use crate::tiny::{Made, Maker};
use crate::tiny_reader::{
    DESCRIBER_EPS, READER_HEAD, READER_HEADS, READER_HIDDEN, READER_INNER, READER_LAYERS, READER_SHARED, READER_THETA,
    READER_WORDS, TinyMaking, TinyManner, TinyReader, worded_tokenizer,
};

pub const TOWER_LAYERS: usize = 2;
pub const TOWER_HIDDEN: usize = 16;
pub const TOWER_HEADS: usize = 2;
pub const TOWER_INNER: usize = 24;
pub const TOWER_PATCH: usize = 2;
pub const TOWER_MERGE: usize = 2;
pub const TOWER_LONGEST: usize = 24;
pub const TOWER_BASE: f32 = 50.0;
pub const TOWER_MIDDLE: [f32; 3] = [0.5, 0.4, 0.3];
pub const TOWER_SPREAD: [f32; 3] = [0.2, 0.3, 0.4];
const DESCRIBER_SEED: u64 = 29;
const LOUDER: f32 = 300_000.0;
const TOWER_SIDE: &str = "model.vision_encoder";
const DESCRIBER_SPECIALS: [&str; 7] =
    ["<unk>", "<|endoftext|>", "<|im_start|>", "<|im_end|>", "<|image_pad|>", "<|vision_pad|>", "<|vision_end|>"];
const DESCRIBER_PLAIN: [&str; 4] = ["system", "user", "assistant", "grounding"];

#[must_use]
pub fn describer_tokenizer() -> String {
    worded_tokenizer(&DESCRIBER_SPECIALS, &DESCRIBER_PLAIN)
}

#[must_use]
pub fn describer_config() -> String {
    format!(
        "{{\"model_type\": \"mistral3\", \"multimodal_projector_bias\": false, \"projector_hidden_act\": \"gelu\", \
         \"spatial_merge_size\": {TOWER_MERGE}, \"vision_feature_layer\": -1, \"text_config\": {{\
         \"model_type\": \"qwen3\", \"hidden_size\": {READER_HIDDEN}, \"num_hidden_layers\": {READER_LAYERS}, \
         \"num_attention_heads\": {READER_HEADS}, \"num_key_value_heads\": {READER_SHARED}, \
         \"head_dim\": {READER_HEAD}, \"intermediate_size\": {READER_INNER}, \"vocab_size\": {READER_WORDS}, \
         \"rms_norm_eps\": {DESCRIBER_EPS}, \"rope_theta\": {READER_THETA}, \"hidden_act\": \"silu\", \
         \"attention_bias\": false, \"max_position_embeddings\": 512, \"tie_word_embeddings\": true}}, \
         \"vision_config\": {{\"model_type\": \"pixtral\", \"hidden_size\": {TOWER_HIDDEN}, \
         \"num_hidden_layers\": {TOWER_LAYERS}, \"num_attention_heads\": {TOWER_HEADS}, \
         \"intermediate_size\": {TOWER_INNER}, \"patch_size\": {TOWER_PATCH}, \"rope_theta\": {TOWER_BASE}, \
         \"hidden_act\": \"silu\"}}}}"
    )
}

#[must_use]
pub fn describer_processing() -> String {
    format!(
        "{{\"image_processor\": {{\"image_mean\": {TOWER_MIDDLE:?}, \"image_std\": {TOWER_SPREAD:?}, \
         \"patch_size\": {TOWER_PATCH}, \"rescale_factor\": 0.00392156862745098, \
         \"size\": {{\"longest_edge\": {TOWER_LONGEST}}}}}, \"spatial_merge_size\": {TOWER_MERGE}}}"
    )
}

fn make_tower(maker: &mut Maker) -> Made {
    let patch = [TOWER_HIDDEN, 3, TOWER_PATCH, TOWER_PATCH];
    maker.put(&format!("{TOWER_SIDE}.patch_conv.weight"), &patch, 0.0, 0.4)?;
    maker.scale(&format!("{TOWER_SIDE}.ln_pre.weight"), TOWER_HIDDEN)?;
    for number in 0..TOWER_LAYERS {
        let part = |name: &str| format!("{TOWER_SIDE}.transformer.layers.{number}.{name}.weight");
        maker.scale(&part("attention_norm"), TOWER_HIDDEN)?;
        for projection in ["q_proj", "k_proj", "v_proj", "o_proj"] {
            maker.matrix(&part(&format!("attention.{projection}")), TOWER_HIDDEN, TOWER_HIDDEN)?;
        }
        maker.scale(&part("ffn_norm"), TOWER_HIDDEN)?;
        maker.matrix(&part("feed_forward.gate_proj"), TOWER_INNER, TOWER_HIDDEN)?;
        maker.matrix(&part("feed_forward.up_proj"), TOWER_INNER, TOWER_HIDDEN)?;
        maker.matrix(&part("feed_forward.down_proj"), TOWER_HIDDEN, TOWER_INNER)?;
    }
    let corners = TOWER_HIDDEN.saturating_mul(TOWER_MERGE).saturating_mul(TOWER_MERGE);
    maker.scale("model.vision_projection.norm.weight", TOWER_HIDDEN)?;
    maker.matrix("model.vision_projection.patch_merger.merging_layer.weight", TOWER_HIDDEN, corners)?;
    maker.matrix("model.vision_projection.linear_1.weight", READER_HIDDEN, TOWER_HIDDEN)?;
    maker.matrix("model.vision_projection.linear_2.weight", READER_HIDDEN, READER_HIDDEN)
}

fn make_loud_tower(maker: &mut Maker) -> Made {
    make_tower(maker)?;
    let last =
        format!("{TOWER_SIDE}.transformer.layers.{}.feed_forward.down_proj.weight", TOWER_LAYERS.saturating_sub(1));
    let weight = maker.held.get_mut(&last).ok_or("the picture side lacks its last way down")?;
    weight.values.iter_mut().for_each(|value| *value *= LOUDER);
    Ok(())
}

pub fn published_describer(folder: &Path) -> Result<TinyReader, Box<dyn Error>> {
    publish(folder, make_tower)
}

pub fn published_loud_describer(folder: &Path) -> Result<TinyReader, Box<dyn Error>> {
    publish(folder, make_loud_tower)
}

fn publish(folder: &Path, seeing: fn(&mut Maker) -> Made) -> Result<TinyReader, Box<dyn Error>> {
    let texts = BTreeMap::from([
        ("tokenizer.json", describer_tokenizer()),
        ("config.json", describer_config()),
        ("processor_config.json", describer_processing()),
    ]);
    TinyMaking { seed: DESCRIBER_SEED, manner: TinyManner::DESCRIBER, texts, seeing }.publish(folder)
}

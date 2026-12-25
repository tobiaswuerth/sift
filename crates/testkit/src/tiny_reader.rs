use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use crate::seeded::Seeded;
use crate::tiny::{Maker, save, tokenizer};

pub const READER_LAYERS: usize = 2;
pub const READER_HIDDEN: usize = 32;
pub const READER_HEADS: usize = 4;
pub const READER_SHARED: usize = 2;
pub const READER_HEAD: usize = 16;
pub const READER_INNER: usize = 48;
pub const READER_WORDS: usize = 40;
pub const READER_EPS: f32 = 1.0e-5;
pub const READER_THETA: f32 = 100.0;
pub const READER_SECTIONS: [usize; 3] = [2, 3, 3];
const READER_SEED: u64 = 11;
const READER_PICTURE_SIDE: usize = 4;

pub struct TinyReader {
    held: BTreeMap<String, Vec<f32>>,
}

impl TinyReader {
    #[must_use]
    pub fn weight(&self, name: &str) -> &[f32] {
        self.held.get(name).map_or(&[], Vec::as_slice)
    }
}

fn config() -> String {
    format!(
        "{{\"model_type\": \"paddleocr_vl\", \"hidden_size\": {READER_HIDDEN}, \"num_hidden_layers\": {READER_LAYERS}, \
         \"num_attention_heads\": {READER_HEADS}, \"num_key_value_heads\": {READER_SHARED}, \"head_dim\": {READER_HEAD}, \
         \"intermediate_size\": {READER_INNER}, \"vocab_size\": {READER_WORDS}, \"rms_norm_eps\": {READER_EPS}, \
         \"rope_theta\": {READER_THETA}, \"use_3d_rope\": true, \"hidden_act\": \"silu\", \"use_bias\": false, \
         \"tie_word_embeddings\": false, \"vision_config\": {{\"hidden_size\": {READER_PICTURE_SIDE}}}}}"
    )
}

fn made() -> Result<Maker, Box<dyn Error>> {
    let mut maker = Maker { seeded: Seeded::new(READER_SEED), held: BTreeMap::new() };
    let queried = READER_HEADS.saturating_mul(READER_HEAD);
    let shared = READER_SHARED.saturating_mul(READER_HEAD);
    maker.matrix("model.embed_tokens.weight", READER_WORDS, READER_HIDDEN)?;
    for number in 0..READER_LAYERS {
        let named = |name: &str| format!("model.layers.{number}.{name}.weight");
        maker.scale(&named("input_layernorm"), READER_HIDDEN)?;
        maker.matrix(&named("self_attn.q_proj"), queried, READER_HIDDEN)?;
        maker.matrix(&named("self_attn.k_proj"), shared, READER_HIDDEN)?;
        maker.matrix(&named("self_attn.v_proj"), shared, READER_HIDDEN)?;
        maker.matrix(&named("self_attn.o_proj"), READER_HIDDEN, queried)?;
        maker.scale(&named("post_attention_layernorm"), READER_HIDDEN)?;
        maker.matrix(&named("mlp.gate_proj"), READER_INNER, READER_HIDDEN)?;
        maker.matrix(&named("mlp.up_proj"), READER_INNER, READER_HIDDEN)?;
        maker.matrix(&named("mlp.down_proj"), READER_HIDDEN, READER_INNER)?;
    }
    maker.scale("model.norm.weight", READER_HIDDEN)?;
    maker.matrix("lm_head.weight", READER_WORDS, READER_HIDDEN)?;
    maker.matrix("visual.patch_embedding.weight", READER_PICTURE_SIDE, READER_PICTURE_SIDE)?;
    maker.matrix("mlp_AR.linear_2.weight", READER_HIDDEN, READER_PICTURE_SIDE)?;
    Ok(maker)
}

pub fn published(folder: &Path) -> Result<TinyReader, Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join("tokenizer.json"), tokenizer())?;
    fs::write(folder.join("config.json"), config())?;
    let maker = made()?;
    save(&folder.join("model.safetensors"), &maker.held)?;
    let held = maker.held.into_iter().map(|(name, weight)| (name, weight.values)).collect();
    Ok(TinyReader { held })
}

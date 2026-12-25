use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use crate::seeded::Seeded;
use crate::tiny::{Made, Maker, save};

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
pub const SIGHT_LAYERS: usize = 2;
pub const SIGHT_HIDDEN: usize = 16;
pub const SIGHT_HEADS: usize = 2;
pub const SIGHT_INNER: usize = 24;
pub const SIGHT_PATCH: usize = 2;
pub const SIGHT_SIDE: usize = 3;
pub const SIGHT_MERGE: usize = 2;
pub const SIGHT_COLOURS: usize = 3;
pub const SIGHT_EPS: f32 = 1.0e-6;
pub const SIGHT_JOIN_EPS: f32 = 1.0e-5;
pub const SIGHT_BASE: f32 = 10_000.0;
const READER_SEED: u64 = 11;
const SIGHT: &str = "visual.vision_model";
const UNUSED_PLACES: usize = 4;

pub struct TinyReader {
    held: BTreeMap<String, Vec<f32>>,
}

impl TinyReader {
    #[must_use]
    pub fn weight(&self, name: &str) -> &[f32] {
        self.held.get(name).map_or(&[], Vec::as_slice)
    }
}

const READER_SPECIALS: [&str; 7] =
    ["<unk>", "<s>", "</s>", "<|begin_of_sentence|>", "<|IMAGE_START|>", "<|IMAGE_PLACEHOLDER|>", "<|IMAGE_END|>"];
const READER_PLAIN: [&str; 8] = ["User", ":", "OCR", "Assistant", "Table", "Recognition", "Formula", "Chart"];

#[must_use]
pub fn reader_tokenizer() -> String {
    let filler =
        (READER_SPECIALS.len().saturating_add(READER_PLAIN.len())..READER_WORDS).map(|place| format!("word{place}"));
    let words = READER_SPECIALS.iter().chain(&READER_PLAIN).map(|word| (*word).to_owned()).chain(filler);
    let vocab: Vec<String> = words.enumerate().map(|(place, word)| format!("\"{word}\": {place}")).collect();
    let added = |(place, word): (usize, &&str)| {
        format!(
            "{{\"id\": {place}, \"content\": \"{word}\", \"single_word\": false, \"lstrip\": false, \
             \"rstrip\": false, \"normalized\": false, \"special\": true}}"
        )
    };
    let specials: Vec<String> = READER_SPECIALS.iter().enumerate().map(added).collect();
    format!(
        "{{\"version\": \"1.0\", \"truncation\": null, \"padding\": null, \"added_tokens\": [{}], \
         \"normalizer\": null, \"pre_tokenizer\": {{\"type\": \"Whitespace\"}}, \"post_processor\": null, \
         \"decoder\": null, \"model\": {{\"type\": \"WordLevel\", \"vocab\": {{{}}}, \"unk_token\": \"<unk>\"}}}}",
        specials.join(", "),
        vocab.join(", ")
    )
}

fn config() -> String {
    let picture = SIGHT_SIDE.saturating_mul(SIGHT_PATCH);
    format!(
        "{{\"model_type\": \"paddleocr_vl\", \"hidden_size\": {READER_HIDDEN}, \"num_hidden_layers\": {READER_LAYERS}, \
         \"num_attention_heads\": {READER_HEADS}, \"num_key_value_heads\": {READER_SHARED}, \"head_dim\": {READER_HEAD}, \
         \"intermediate_size\": {READER_INNER}, \"vocab_size\": {READER_WORDS}, \"rms_norm_eps\": {READER_EPS}, \
         \"rope_theta\": {READER_THETA}, \"use_3d_rope\": true, \"hidden_act\": \"silu\", \"use_bias\": false, \
         \"tie_word_embeddings\": false, \"vision_config\": {{\"hidden_size\": {SIGHT_HIDDEN}, \
         \"num_hidden_layers\": {SIGHT_LAYERS}, \"num_attention_heads\": {SIGHT_HEADS}, \
         \"intermediate_size\": {SIGHT_INNER}, \"patch_size\": {SIGHT_PATCH}, \"image_size\": {picture}, \
         \"spatial_merge_size\": {SIGHT_MERGE}, \"layer_norm_eps\": {SIGHT_EPS}, \
         \"hidden_act\": \"gelu_pytorch_tanh\"}}}}"
    )
}

pub const SIGHT_LEAST: usize = 16;
pub const SIGHT_MOST: usize = 4096;

fn picturing() -> String {
    format!(
        "{{\"min_pixels\": {SIGHT_LEAST}, \"max_pixels\": {SIGHT_MOST}, \"image_mean\": [0.5, 0.5, 0.5], \
         \"image_std\": [0.5, 0.5, 0.5], \"patch_size\": {SIGHT_PATCH}, \"merge_size\": {SIGHT_MERGE}}}"
    )
}

fn make_linear(maker: &mut Maker, part: &str, rows: usize, columns: usize) -> Made {
    maker.matrix(&format!("{part}.weight"), rows, columns)?;
    maker.bias(&format!("{part}.bias"), rows)
}

fn make_norm(maker: &mut Maker, part: &str) -> Made {
    maker.scale(&format!("{part}.weight"), SIGHT_HIDDEN)?;
    maker.bias(&format!("{part}.bias"), SIGHT_HIDDEN)
}

fn make_sight(maker: &mut Maker) -> Made {
    let patch = [SIGHT_HIDDEN, SIGHT_COLOURS, SIGHT_PATCH, SIGHT_PATCH];
    maker.put(&format!("{SIGHT}.embeddings.patch_embedding.weight"), &patch, 0.0, 0.4)?;
    maker.bias(&format!("{SIGHT}.embeddings.patch_embedding.bias"), SIGHT_HIDDEN)?;
    let places = SIGHT_SIDE.saturating_mul(SIGHT_SIDE);
    maker.matrix(&format!("{SIGHT}.embeddings.position_embedding.weight"), places, SIGHT_HIDDEN)?;
    maker.matrix(&format!("{SIGHT}.embeddings.packing_position_embedding.weight"), UNUSED_PLACES, SIGHT_HIDDEN)?;
    for number in 0..SIGHT_LAYERS {
        let part = |name: &str| format!("{SIGHT}.encoder.layers.{number}.{name}");
        make_norm(maker, &part("layer_norm1"))?;
        for projection in ["q_proj", "k_proj", "v_proj", "out_proj"] {
            make_linear(maker, &part(&format!("self_attn.{projection}")), SIGHT_HIDDEN, SIGHT_HIDDEN)?;
        }
        make_norm(maker, &part("layer_norm2"))?;
        make_linear(maker, &part("mlp.fc1"), SIGHT_INNER, SIGHT_HIDDEN)?;
        make_linear(maker, &part("mlp.fc2"), SIGHT_HIDDEN, SIGHT_INNER)?;
    }
    make_norm(maker, &format!("{SIGHT}.post_layernorm"))?;
    maker.put(&format!("{SIGHT}.head.probe"), &[1, 1, SIGHT_HIDDEN], 0.0, 0.4)?;
    make_norm(maker, "mlp_AR.pre_norm")?;
    let joined = SIGHT_HIDDEN.saturating_mul(SIGHT_MERGE).saturating_mul(SIGHT_MERGE);
    make_linear(maker, "mlp_AR.linear_1", joined, joined)?;
    make_linear(maker, "mlp_AR.linear_2", READER_HIDDEN, joined)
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
    make_sight(&mut maker)?;
    Ok(maker)
}

pub fn published(folder: &Path) -> Result<TinyReader, Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join("tokenizer.json"), reader_tokenizer())?;
    fs::write(folder.join("config.json"), config())?;
    fs::write(folder.join("preprocessor_config.json"), picturing())?;
    let maker = made()?;
    save(&folder.join("model.safetensors"), &maker.held)?;
    let held = maker.held.into_iter().map(|(name, weight)| (name, weight.values)).collect();
    Ok(TinyReader { held })
}

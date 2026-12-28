use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use sift_core::num::wide;
use sift_core::time::{Clock, Deadline};
use sift_encode::words::RowWords;
use sift_model::package::{PackageWords, Trust};
use sift_store::disk::Disk;

use crate::clock::Still;
use crate::seeded::{Seeded, VOCABULARY};

pub(crate) type Made = Result<(), Box<dyn Error>>;

const HIDDEN: usize = 16;
const INNER: usize = 24;
const SPECIALS: usize = 3;
const HEAD: usize = 4;
const HEADER_LENGTH_BYTES: usize = 8;
pub const WIDE: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TinyModel {
    Qwen3,
    Qwen3Mha,
    Qwen3Wide,
    ModernBert,
    Ranker,
}

const fn vocabulary() -> usize {
    VOCABULARY.len().saturating_add(SPECIALS)
}

#[must_use]
pub fn id(word: &str) -> Option<u32> {
    VOCABULARY
        .iter()
        .position(|known| *known == word)
        .and_then(|place| u32::try_from(place.saturating_add(SPECIALS)).ok())
}

#[must_use]
pub fn tokenizer() -> String {
    let vocab: Vec<String> = ["<unk>", "<s>", "</s>"]
        .iter()
        .chain(VOCABULARY)
        .enumerate()
        .map(|(place, word)| format!("\"{word}\": {place}"))
        .collect();
    let special = |name: &str, place: u32| {
        format!("\"{name}\": {{\"id\": \"{name}\", \"ids\": [{place}], \"tokens\": [\"{name}\"]}}")
    };
    let start = "{\"SpecialToken\": {\"id\": \"<s>\", \"type_id\": 0}}";
    let end = "{\"SpecialToken\": {\"id\": \"</s>\", \"type_id\": 0}}";
    let first = "{\"Sequence\": {\"id\": \"A\", \"type_id\": 0}}";
    let second = "{\"Sequence\": {\"id\": \"B\", \"type_id\": 1}}";
    format!(
        "{{\"version\": \"1.0\", \"truncation\": null, \"padding\": null, \"added_tokens\": [], \"normalizer\": null, \
         \"pre_tokenizer\": {{\"type\": \"Whitespace\"}}, \"decoder\": null, \
         \"post_processor\": {{\"type\": \"TemplateProcessing\", \"single\": [{start}, {first}, {end}], \
         \"pair\": [{start}, {first}, {end}, {second}, {end}], \
         \"special_tokens\": {{{}, {}}}}}, \
         \"model\": {{\"type\": \"WordLevel\", \"vocab\": {{{}}}, \"unk_token\": \"<unk>\"}}}}",
        special("<s>", 1),
        special("</s>", 2),
        vocab.join(", ")
    )
}

pub fn packaged(to: &Path, kind: TinyModel) -> Result<PathBuf, Box<dyn Error>> {
    packaged_with(to, kind, "", "")
}

pub fn row_words(to: &Path) -> Result<RowWords, Box<dyn Error>> {
    let path = packaged(to, TinyModel::Qwen3)?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let words = PackageWords::open(&Disk::from(clock), &path, Trust::Name, deadline)?;
    Ok(RowWords::load(&words)?)
}

pub fn packaged_long(to: &Path, places: u32) -> Result<PathBuf, Box<dyn Error>> {
    let runtime = crate::runtime::shared()?;
    let published = to.join("tiny-published");
    write(&published, TinyModel::Qwen3)?;
    let config = published.join("config.json");
    let longer = format!("\"max_position_embeddings\": {places}");
    fs::write(&config, fs::read_to_string(&config)?.replace("\"max_position_embeddings\": 64", &longer))?;
    let packed = sift_infer::pack::pack(&published, to, wide(HIDDEN).try_into()?, runtime)?;
    Ok(packed.path)
}

pub fn packaged_with(to: &Path, kind: TinyModel, query: &str, passage: &str) -> Result<PathBuf, Box<dyn Error>> {
    let runtime = crate::runtime::shared()?;
    let published = to.join("tiny-published");
    if published.exists() {
        fs::remove_dir_all(&published)?;
    }
    write(&published, kind)?;
    if !query.is_empty() || !passage.is_empty() {
        let prompts =
            format!("{{\"prompts\":{{\"query\":{},\"document\":{}}}}}", quoted_text(query), quoted_text(passage));
        fs::write(published.join("config_sentence_transformers.json"), prompts)?;
    }
    let width = if kind == TinyModel::Ranker { 1 } else { HIDDEN };
    let packed = sift_infer::pack::pack(&published, to, wide(width).try_into()?, runtime)?;
    Ok(packed.path)
}

fn quoted_text(text: &str) -> String {
    let mut shown = String::from("\"");
    for letter in text.chars() {
        if letter == char::from(34) || letter == char::from(92) {
            shown.push(char::from(92));
        }
        shown.push(letter);
    }
    shown.push('"');
    shown
}

pub fn write(folder: &Path, kind: TinyModel) -> Made {
    fs::create_dir_all(folder)?;
    fs::write(folder.join("tokenizer.json"), tokenizer())?;
    fs::write(folder.join("config.json"), config(kind))?;
    if kind != TinyModel::Ranker {
        let width = if kind == TinyModel::Qwen3Wide { WIDE } else { HIDDEN };
        embeds(folder, width)?;
    }
    let mut maker = Maker { seeded: Seeded::new(seed(kind)), held: BTreeMap::new() };
    match kind {
        TinyModel::Qwen3 => qwen3(&mut maker, 2, "")?,
        TinyModel::Qwen3Mha => qwen3(&mut maker, 4, "")?,
        TinyModel::Qwen3Wide => {
            qwen3(&mut maker, 2, "model.")?;
            maker.matrix("linear.weight", WIDE, HIDDEN)?;
        }
        TinyModel::ModernBert => modernbert(&mut maker, "")?,
        TinyModel::Ranker => ranker(&mut maker)?,
    }
    save(&folder.join("model.safetensors"), &maker.held)
}

fn embeds(folder: &Path, width: usize) -> Made {
    let pooling = format!(
        "{{\"word_embedding_dimension\": {width}, \"pooling_mode_cls_token\": false, \
         \"pooling_mode_mean_tokens\": true, \"pooling_mode_max_tokens\": false, \
         \"pooling_mode_lasttoken\": false}}"
    );
    fs::create_dir_all(folder.join("1_Pooling"))?;
    fs::write(folder.join("1_Pooling").join("config.json"), pooling)?;
    let steps = ["Transformer", "Pooling", "Normalize"];
    let listed = steps.map(|step| format!("{{\"type\": \"sentence_transformers.models.{step}\"}}"));
    fs::write(folder.join("modules.json"), format!("[{}]", listed.join(", ")))?;
    Ok(())
}

pub(crate) fn save(path: &Path, held: &BTreeMap<String, Weight>) -> Made {
    let mut header = String::from("{");
    let mut offset = 0_u64;
    let mut data = Vec::new();
    for (place, (name, weight)) in held.iter().enumerate() {
        let bytes: Vec<u8> = weight.values.iter().flat_map(|value| value.to_le_bytes()).collect();
        let end = offset.checked_add(wide(bytes.len())).ok_or("a weights file beyond 64 bits")?;
        if place > 0 {
            header.push(',');
        }
        let sides: Vec<String> = weight.sides.iter().map(ToString::to_string).collect();
        let entry = format!(
            "\"{name}\":{{\"dtype\":\"F32\",\"shape\":[{}],\"data_offsets\":[{offset},{end}]}}",
            sides.join(",")
        );
        header.push_str(&entry);
        data.extend(bytes);
        offset = end;
    }
    header.push('}');
    let header = header.into_bytes();
    let length = wide(header.len()).to_le_bytes();
    let mut bytes = Vec::with_capacity(HEADER_LENGTH_BYTES.saturating_add(header.len()).saturating_add(data.len()));
    bytes.extend(length);
    bytes.extend(&header);
    bytes.extend(&data);
    fs::write(path, bytes)?;
    Ok(())
}

const fn seed(kind: TinyModel) -> u64 {
    match kind {
        TinyModel::Qwen3 => 1,
        TinyModel::Qwen3Mha => 5,
        TinyModel::Qwen3Wide => 7,
        TinyModel::ModernBert => 2,
        TinyModel::Ranker => 3,
    }
}

fn config(kind: TinyModel) -> String {
    let modern = "\"model_type\": \"modernbert\", \"num_hidden_layers\": 3, \"hidden_size\": 16, \
        \"num_attention_heads\": 4, \"norm_eps\": 1e-5, \"local_attention\": 4, \"hidden_activation\": \"gelu\", \
        \"layer_types\": [\"full_attention\", \"sliding_attention\", \"full_attention\"], \
        \"rope_parameters\": {\"full_attention\": {\"rope_theta\": 160000.0, \"rope_type\": \"default\"}, \
        \"sliding_attention\": {\"rope_theta\": 10000.0, \"rope_type\": \"default\"}}, \
        \"max_position_embeddings\": 64";
    let shared = if kind == TinyModel::Qwen3Mha { 4 } else { 2 };
    match kind {
        TinyModel::Qwen3 | TinyModel::Qwen3Mha | TinyModel::Qwen3Wide => format!(
            "{{\"model_type\": \"qwen3\", \"use_bidirectional_attention\": true, \"num_hidden_layers\": 2, \
             \"hidden_size\": 16, \"num_attention_heads\": 4, \"num_key_value_heads\": {shared}, \"head_dim\": 4, \
             \"rms_norm_eps\": 1e-6, \"rope_theta\": 10000.0, \"max_position_embeddings\": 64}}"
        ),
        TinyModel::ModernBert => format!("{{\"architectures\": [\"ModernBertModel\"], {modern}}}"),
        TinyModel::Ranker => format!(
            "{{\"architectures\": [\"ModernBertForSequenceClassification\"], \"classifier_pooling\": \"mean\", \
             \"classifier_activation\": \"gelu\", {modern}}}"
        ),
    }
}

pub(crate) struct Weight {
    pub(crate) sides: Vec<u64>,
    pub(crate) values: Vec<f32>,
}

pub(crate) struct Maker {
    pub(crate) seeded: Seeded,
    pub(crate) held: BTreeMap<String, Weight>,
}

impl Maker {
    pub(crate) fn put(&mut self, name: &str, shape: &[usize], around: f32, spread: f32) -> Made {
        let count = shape
            .iter()
            .try_fold(1_usize, |total, side| total.checked_mul(*side))
            .ok_or("a weight shape beyond what a machine holds")?;
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            let drawn = i16::try_from(self.seeded.below(2001))?.saturating_sub(1000);
            values.push(around + spread * f32::from(drawn) / 1000.0);
        }
        let sides = shape.iter().map(|side| wide(*side)).collect();
        self.held.insert(name.to_owned(), Weight { sides, values });
        Ok(())
    }

    pub(crate) fn matrix(&mut self, name: &str, rows: usize, columns: usize) -> Made {
        self.put(name, &[rows, columns], 0.0, 0.4)
    }

    pub(crate) fn scale(&mut self, name: &str, length: usize) -> Made {
        self.put(name, &[length], 1.0, 0.2)
    }

    pub(crate) fn bias(&mut self, name: &str, length: usize) -> Made {
        self.put(name, &[length], 0.0, 0.1)
    }
}

fn qwen3(maker: &mut Maker, shared: usize, prefix: &str) -> Made {
    maker.matrix(&format!("{prefix}embed_tokens.weight"), vocabulary(), HIDDEN)?;
    for number in 0..2 {
        let named = |name: &str| format!("{prefix}layers.{number}.{name}.weight");
        maker.scale(&named("input_layernorm"), HIDDEN)?;
        maker.matrix(&named("self_attn.q_proj"), 16, HIDDEN)?;
        maker.matrix(&named("self_attn.k_proj"), shared.saturating_mul(HEAD), HIDDEN)?;
        maker.matrix(&named("self_attn.v_proj"), shared.saturating_mul(HEAD), HIDDEN)?;
        maker.matrix(&named("self_attn.o_proj"), HIDDEN, 16)?;
        maker.scale(&named("self_attn.q_norm"), 4)?;
        maker.scale(&named("self_attn.k_norm"), 4)?;
        maker.scale(&named("post_attention_layernorm"), HIDDEN)?;
        maker.matrix(&named("mlp.gate_proj"), INNER, HIDDEN)?;
        maker.matrix(&named("mlp.up_proj"), INNER, HIDDEN)?;
        maker.matrix(&named("mlp.down_proj"), HIDDEN, INNER)?;
    }
    maker.scale(&format!("{prefix}norm.weight"), HIDDEN)
}

fn modernbert(maker: &mut Maker, prefix: &str) -> Made {
    maker.matrix(&format!("{prefix}embeddings.tok_embeddings.weight"), vocabulary(), HIDDEN)?;
    maker.scale(&format!("{prefix}embeddings.norm.weight"), HIDDEN)?;
    for number in 0..3 {
        let named = |name: &str| format!("{prefix}layers.{number}.{name}.weight");
        if number > 0 {
            maker.scale(&named("attn_norm"), HIDDEN)?;
        }
        maker.matrix(&named("attn.Wqkv"), 3 * HIDDEN, HIDDEN)?;
        maker.matrix(&named("attn.Wo"), HIDDEN, HIDDEN)?;
        maker.scale(&named("mlp_norm"), HIDDEN)?;
        maker.matrix(&named("mlp.Wi"), 2 * INNER, HIDDEN)?;
        maker.matrix(&named("mlp.Wo"), HIDDEN, INNER)?;
    }
    maker.scale(&format!("{prefix}final_norm.weight"), HIDDEN)
}

fn ranker(maker: &mut Maker) -> Made {
    modernbert(maker, "model.")?;
    maker.matrix("head.dense.weight", HIDDEN, HIDDEN)?;
    maker.scale("head.norm.weight", HIDDEN)?;
    maker.matrix("classifier.weight", 1, HIDDEN)?;
    maker.bias("classifier.bias", 1)
}

use std::collections::BTreeMap;
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use sift_core::num::wide;

use crate::seeded::{Seeded, VOCABULARY};

type Made = Result<(), Box<dyn Error>>;

const HIDDEN: usize = 16;
const INNER: usize = 24;
const PLACES: usize = 40;
const SPECIALS: usize = 3;
const HEAD: usize = 4;
const HEADER_LENGTH_BYTES: usize = 8;
pub const WIDE: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TinyModel {
    Qwen3,
    Qwen3Mha,
    Qwen3Both,
    Qwen3Wide,
    ModernBert,
    Ranker,
    Bert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pooled {
    Last,
    First,
    Mean,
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

pub fn packaged(to: &Path, kind: TinyModel, pooled: Pooled) -> Result<PathBuf, Box<dyn Error>> {
    packaged_with(to, kind, pooled, "", "")
}

pub fn packaged_with(
    to: &Path,
    kind: TinyModel,
    pooled: Pooled,
    query: &str,
    passage: &str,
) -> Result<PathBuf, Box<dyn Error>> {
    let Some(library) = crate::runtime::library() else {
        return Err("ORT_DYLIB_PATH names no runtime: run `cargo xtask gate tools`".into());
    };
    let published = to.join("tiny-published");
    if published.exists() {
        fs::remove_dir_all(&published)?;
    }
    write(&published, kind, pooled)?;
    if !query.is_empty() || !passage.is_empty() {
        let prompts =
            format!("{{\"prompts\":{{\"query\":{},\"document\":{}}}}}", quoted_text(query), quoted_text(passage));
        fs::write(published.join("config_sentence_transformers.json"), prompts)?;
    }
    let width = if kind == TinyModel::Ranker { 1 } else { HIDDEN };
    let packed = sift_infer::pack::pack(&published, to, wide(width).try_into()?, &library)?;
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

pub fn write(folder: &Path, kind: TinyModel, pooled: Pooled) -> Made {
    fs::create_dir_all(folder.join("1_Pooling"))?;
    fs::write(folder.join("tokenizer.json"), tokenizer())?;
    fs::write(folder.join("config.json"), config(kind, pooled))?;
    if kind != TinyModel::Ranker {
        let mode = |wanted| pooled == wanted;
        let width = if kind == TinyModel::Qwen3Wide { WIDE } else { HIDDEN };
        let pooling = format!(
            "{{\"word_embedding_dimension\": {width}, \"pooling_mode_cls_token\": {}, \
             \"pooling_mode_mean_tokens\": {}, \"pooling_mode_lasttoken\": {}}}",
            mode(Pooled::First),
            mode(Pooled::Mean),
            mode(Pooled::Last)
        );
        fs::write(folder.join("1_Pooling").join("config.json"), pooling)?;
    }
    if let Some(last) = last_step(kind) {
        let step = |named: &str| format!("{{\"type\": \"{named}\"}}");
        let steps = ["sentence_transformers.models.Transformer", "sentence_transformers.models.Pooling", last];
        fs::write(folder.join("modules.json"), format!("[{}]", steps.map(step).join(", ")))?;
    }
    let mut maker = Maker { seeded: Seeded::new(seed(kind)), held: BTreeMap::new() };
    match kind {
        TinyModel::Qwen3 | TinyModel::Qwen3Both => qwen3(&mut maker, 2, "")?,
        TinyModel::Qwen3Mha => qwen3(&mut maker, 4, "")?,
        TinyModel::Qwen3Wide => {
            qwen3(&mut maker, 2, "model.")?;
            maker.matrix("linear.weight", WIDE, HIDDEN)?;
        }
        TinyModel::ModernBert => modernbert(&mut maker, "")?,
        TinyModel::Ranker => ranker(&mut maker)?,
        TinyModel::Bert => bert(&mut maker)?,
    }
    save(&folder.join("model.safetensors"), &maker.held)
}

fn save(path: &Path, held: &BTreeMap<String, Weight>) -> Made {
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
        write!(
            &mut header,
            "\"{name}\":{{\"dtype\":\"F32\",\"shape\":[{}],\"data_offsets\":[{offset},{end}]}}",
            sides.join(",")
        )?;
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

const fn last_step(kind: TinyModel) -> Option<&'static str> {
    match kind {
        TinyModel::Qwen3Both => Some("st_quantize.FlexibleQuantizer"),
        TinyModel::Qwen3Wide => Some("sentence_transformers.models.Normalize"),
        TinyModel::Qwen3 | TinyModel::Qwen3Mha | TinyModel::ModernBert | TinyModel::Ranker | TinyModel::Bert => None,
    }
}

const fn seed(kind: TinyModel) -> u64 {
    match kind {
        TinyModel::Qwen3 => 1,
        TinyModel::Qwen3Mha => 5,
        TinyModel::Qwen3Both => 6,
        TinyModel::Qwen3Wide => 7,
        TinyModel::ModernBert => 2,
        TinyModel::Ranker => 3,
        TinyModel::Bert => 4,
    }
}

fn config(kind: TinyModel, pooled: Pooled) -> String {
    let modern = "\"num_hidden_layers\": 3, \"hidden_size\": 16, \"num_attention_heads\": 4, \"norm_eps\": 1e-5, \
        \"global_rope_theta\": 160000.0, \"local_rope_theta\": 10000.0, \"local_attention\": 4, \
        \"layer_types\": [\"full_attention\", \"sliding_attention\", \"full_attention\"], \
        \"max_position_embeddings\": 64, \"pad_token_id\": 0";
    match kind {
        TinyModel::Qwen3 | TinyModel::Qwen3Mha | TinyModel::Qwen3Both | TinyModel::Qwen3Wide => {
            let shared = if kind == TinyModel::Qwen3Mha { 4 } else { 2 };
            let named = if kind == TinyModel::Qwen3Both { "bidirectional_pplx_qwen3" } else { "qwen3" };
            let both = match kind {
                TinyModel::Qwen3Both => ", \"use_bidirectional_attention\": true",
                TinyModel::Qwen3Wide => {
                    ", \"use_bidirectional_attention\": true, \"matryoshka_dimensions\": [256, 512, 1024, 2048]"
                }
                TinyModel::Qwen3
                | TinyModel::Qwen3Mha
                | TinyModel::ModernBert
                | TinyModel::Ranker
                | TinyModel::Bert => "",
            };
            format!(
                "{{\"model_type\": \"{named}\", \"num_hidden_layers\": 2, \"hidden_size\": 16, \
                 \"num_attention_heads\": 4, \"num_key_value_heads\": {shared}, \"head_dim\": 4, \
                 \"rms_norm_eps\": 1e-6, \"rope_theta\": 10000.0, \"max_position_embeddings\": 64, \
                 \"pad_token_id\": 0{both}}}"
            )
        }
        TinyModel::ModernBert => format!("{{\"model_type\": \"modernbert\", {modern}}}"),
        TinyModel::Ranker => {
            let pooling = if pooled == Pooled::First { "cls" } else { "mean" };
            format!(
                "{{\"model_type\": \"modernbert\", \"architectures\": [\"ModernBertForSequenceClassification\"], \
                 \"classifier_pooling\": \"{pooling}\", {modern}}}"
            )
        }
        TinyModel::Bert => "{\"model_type\": \"xlm-roberta\", \"num_hidden_layers\": 2, \"hidden_size\": 16, \
            \"num_attention_heads\": 4, \"layer_norm_eps\": 1e-5, \"max_position_embeddings\": 40, \
            \"pad_token_id\": 1}"
            .to_owned(),
    }
}

struct Weight {
    sides: Vec<u64>,
    values: Vec<f32>,
}

struct Maker {
    seeded: Seeded,
    held: BTreeMap<String, Weight>,
}

impl Maker {
    fn put(&mut self, name: &str, shape: &[usize], around: f32, spread: f32) -> Made {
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

    fn matrix(&mut self, name: &str, rows: usize, columns: usize) -> Made {
        self.put(name, &[rows, columns], 0.0, 0.4)
    }

    fn scale(&mut self, name: &str, length: usize) -> Made {
        self.put(name, &[length], 1.0, 0.2)
    }

    fn bias(&mut self, name: &str, length: usize) -> Made {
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

fn dense(maker: &mut Maker, name: &str, rows: usize, columns: usize) -> Made {
    maker.matrix(&format!("{name}.weight"), rows, columns)?;
    maker.bias(&format!("{name}.bias"), rows)
}

fn norm(maker: &mut Maker, name: &str) -> Made {
    maker.scale(&format!("{name}.weight"), HIDDEN)?;
    maker.bias(&format!("{name}.bias"), HIDDEN)
}

fn bert(maker: &mut Maker) -> Made {
    maker.matrix("embeddings.word_embeddings.weight", vocabulary(), HIDDEN)?;
    maker.matrix("embeddings.position_embeddings.weight", PLACES, HIDDEN)?;
    maker.matrix("embeddings.token_type_embeddings.weight", 2, HIDDEN)?;
    norm(maker, "embeddings.LayerNorm")?;
    for number in 0..2 {
        let named = |name: &str| format!("encoder.layer.{number}.{name}");
        for part in ["query", "key", "value"] {
            dense(maker, &named(&format!("attention.self.{part}")), HIDDEN, HIDDEN)?;
        }
        dense(maker, &named("attention.output.dense"), HIDDEN, HIDDEN)?;
        norm(maker, &named("attention.output.LayerNorm"))?;
        dense(maker, &named("intermediate.dense"), INNER, HIDDEN)?;
        dense(maker, &named("output.dense"), HIDDEN, INNER)?;
        norm(maker, &named("output.LayerNorm"))?;
    }
    Ok(())
}

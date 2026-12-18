use std::collections::HashMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use candle_core::{Device, Tensor};

use crate::seeded::{Seeded, WORDS};

type Made = Result<(), Box<dyn Error>>;

const HIDDEN: usize = 16;
const INNER: usize = 24;
const PLACES: usize = 40;
/// The pooled width of `Kind::Qwen3Wide`, whose weights project to it; the vectors given out keep `WIDE / 2`.
pub const WIDE: usize = 2048;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Qwen3,
    Qwen3Mha,
    /// Reads both ways and squashes its pooled state, as a model trained for 8-bit vectors.
    Qwen3Both,
    /// Reads both ways, keeps its body under `model.` and projects to `WIDE` dimensions, declaring shorter ones.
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

#[must_use]
pub fn id(word: &str) -> Option<u32> {
    WORDS.iter().position(|known| *known == word).and_then(|place| u32::try_from(place + 3).ok())
}

#[must_use]
pub fn tokenizer() -> String {
    let vocab: Vec<String> = ["<unk>", "<s>", "</s>"]
        .iter()
        .chain(WORDS)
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

pub fn write(folder: &Path, kind: Kind, pooled: Pooled) -> Made {
    fs::create_dir_all(folder.join("1_Pooling"))?;
    fs::write(folder.join("tokenizer.json"), tokenizer())?;
    fs::write(folder.join("config.json"), config(kind, pooled))?;
    if kind != Kind::Ranker {
        let mode = |wanted| pooled == wanted;
        let width = if kind == Kind::Qwen3Wide { WIDE } else { HIDDEN };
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
    let mut maker = Maker { seeded: Seeded::new(seed(kind)), held: HashMap::new() };
    match kind {
        Kind::Qwen3 | Kind::Qwen3Both => qwen3(&mut maker, 2, "")?,
        Kind::Qwen3Mha => qwen3(&mut maker, 4, "")?,
        Kind::Qwen3Wide => {
            qwen3(&mut maker, 2, "model.")?;
            maker.matrix("linear.weight", WIDE, HIDDEN)?;
        }
        Kind::ModernBert => modernbert(&mut maker, "")?,
        Kind::Ranker => ranker(&mut maker)?,
        Kind::Bert => bert(&mut maker)?,
    }
    candle_core::safetensors::save(&maker.held, folder.join("model.safetensors"))?;
    Ok(())
}

/// The step a folder's modules.json names after the transformer and the pooling, where the kind writes one.
const fn last_step(kind: Kind) -> Option<&'static str> {
    match kind {
        Kind::Qwen3Both => Some("st_quantize.FlexibleQuantizer"),
        Kind::Qwen3Wide => Some("sentence_transformers.models.Normalize"),
        _ => None,
    }
}

fn seed(kind: Kind) -> u64 {
    match kind {
        Kind::Qwen3 => 1,
        Kind::Qwen3Mha => 5,
        Kind::Qwen3Both => 6,
        Kind::Qwen3Wide => 7,
        Kind::ModernBert => 2,
        Kind::Ranker => 3,
        Kind::Bert => 4,
    }
}

fn config(kind: Kind, pooled: Pooled) -> String {
    let modern = "\"num_hidden_layers\": 3, \"hidden_size\": 16, \"num_attention_heads\": 4, \"norm_eps\": 1e-5, \
        \"global_rope_theta\": 160000.0, \"local_rope_theta\": 10000.0, \"local_attention\": 4, \
        \"layer_types\": [\"full_attention\", \"sliding_attention\", \"full_attention\"], \
        \"max_position_embeddings\": 64, \"pad_token_id\": 0";
    match kind {
        Kind::Qwen3 | Kind::Qwen3Mha | Kind::Qwen3Both | Kind::Qwen3Wide => {
            let shared = if kind == Kind::Qwen3Mha { 4 } else { 2 };
            let named = if kind == Kind::Qwen3Both { "bidirectional_pplx_qwen3" } else { "qwen3" };
            let both = match kind {
                Kind::Qwen3Both => ", \"use_bidirectional_attention\": true",
                Kind::Qwen3Wide => {
                    ", \"use_bidirectional_attention\": true, \"matryoshka_dimensions\": [256, 512, 1024, 2048]"
                }
                _ => "",
            };
            format!(
                "{{\"model_type\": \"{named}\", \"num_hidden_layers\": 2, \"hidden_size\": 16, \
                 \"num_attention_heads\": 4, \"num_key_value_heads\": {shared}, \"head_dim\": 4, \
                 \"rms_norm_eps\": 1e-6, \"rope_theta\": 10000.0, \"max_position_embeddings\": 64, \
                 \"pad_token_id\": 0{both}}}"
            )
        }
        Kind::ModernBert => format!("{{\"model_type\": \"modernbert\", {modern}}}"),
        Kind::Ranker => {
            let pooling = if pooled == Pooled::First { "cls" } else { "mean" };
            format!(
                "{{\"model_type\": \"modernbert\", \"architectures\": [\"ModernBertForSequenceClassification\"], \
                 \"classifier_pooling\": \"{pooling}\", {modern}}}"
            )
        }
        Kind::Bert => "{\"model_type\": \"xlm-roberta\", \"num_hidden_layers\": 2, \"hidden_size\": 16, \
            \"num_attention_heads\": 4, \"layer_norm_eps\": 1e-5, \"max_position_embeddings\": 40, \
            \"pad_token_id\": 1}"
            .to_owned(),
    }
}

struct Maker {
    seeded: Seeded,
    held: HashMap<String, Tensor>,
}

impl Maker {
    fn put(&mut self, name: &str, shape: &[usize], around: f32, spread: f32) -> Made {
        let count = shape.iter().product::<usize>();
        let mut values = Vec::with_capacity(count);
        for _ in 0..count {
            let drawn = i16::try_from(self.seeded.below(2001))? - 1000;
            values.push(around + spread * f32::from(drawn) / 1000.0);
        }
        self.held.insert(name.to_owned(), Tensor::from_vec(values, shape, &Device::Cpu)?);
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
    maker.matrix(&format!("{prefix}embed_tokens.weight"), WORDS.len() + 3, HIDDEN)?;
    for number in 0..2 {
        let named = |name: &str| format!("{prefix}layers.{number}.{name}.weight");
        maker.scale(&named("input_layernorm"), HIDDEN)?;
        maker.matrix(&named("self_attn.q_proj"), 16, HIDDEN)?;
        maker.matrix(&named("self_attn.k_proj"), 4 * shared, HIDDEN)?;
        maker.matrix(&named("self_attn.v_proj"), 4 * shared, HIDDEN)?;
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
    maker.matrix(&format!("{prefix}embeddings.tok_embeddings.weight"), WORDS.len() + 3, HIDDEN)?;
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
    maker.matrix("embeddings.word_embeddings.weight", WORDS.len() + 3, HIDDEN)?;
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

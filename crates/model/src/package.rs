use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::{far, thin, wide};
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

const MOST_TOKENS: u64 = 8192;
/// The widest vector kept of a model that declares shorter ones: a byte a dimension makes a kilobyte a passage.
const MOST_WIDTH: u64 = 1024;
const PIECE: u64 = 32 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Qwen3,
    ModernBert,
    Bert,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pooling {
    Last,
    Mean,
    First,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub family: Family,
    pub layers: usize,
    pub hidden: usize,
    pub heads: usize,
    pub kv_heads: usize,
    pub head_dim: usize,
    pub eps: f32,
    pub theta_full: f64,
    pub theta_near: f64,
    pub window: usize,
    pub full: Vec<bool>,
    pub pad: u32,
    /// Whether a token reads only the tokens before it.
    pub causal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub pooling: Pooling,
    pub ranks: bool,
    /// The dimensions of a vector as it is given out.
    pub width: u32,
    /// The dimensions of the pooled state: more than the hidden size where the weights hold a projection.
    pub pooled: u32,
    /// Whether the pooled state passes a hyperbolic tangent, as models trained for 8-bit vectors have it.
    pub squashed: bool,
    pub most_tokens: u32,
    pub query: String,
    pub passage: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfit {
    Unreadable(Failure),
    Config(String),
    Family(String),
    Tokens(String),
    Extra(&'static str),
    Module(String),
}

impl fmt::Display for Unfit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(failure) => failure.fmt(formatter),
            Self::Config(what) => {
                write!(formatter, "the model's config.json {what}: name a folder holding a whole model")
            }
            Self::Family(named) => {
                write!(
                    formatter,
                    "models of the kind `{named}` cannot be run: use a qwen3, modernbert, bert or xlm-roberta model"
                )
            }
            Self::Tokens(reason) => write!(formatter, "the model's tokenizer.json cannot be used: {reason}"),
            Self::Extra(name) => {
                write!(formatter, "the model's {name} is not JSON: name a folder holding a whole model")
            }
            Self::Module(named) => {
                write!(
                    formatter,
                    "the model's modules.json names the step `{named}`, which cannot be run: use a model of a \
                     transformer, a pooling and at most a normalizing step"
                )
            }
        }
    }
}

impl std::error::Error for Unfit {}

impl From<Failure> for Unfit {
    fn from(failure: Failure) -> Self {
        Self::Unreadable(failure)
    }
}

pub struct Package {
    pub folder: PathBuf,
    pub shape: Shape,
    pub recipe: Recipe,
    pub front: ContentHash,
    pub tokenizer: Vec<u8>,
}

impl Package {
    pub fn open(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let config = whole(files, &folder.join("config.json"), deadline)?;
        let pooling = optional(files, &folder.join("1_Pooling").join("config.json"), deadline)?;
        let prompts = optional(files, &folder.join("config_sentence_transformers.json"), deadline)?;
        let modules = optional(files, &folder.join("modules.json"), deadline)?;
        let tokenizer = whole(files, &folder.join("tokenizer.json"), deadline)?;
        let parsed = json(&config).ok_or_else(|| Unfit::Config("is not JSON".to_owned()))?;
        let shape = shape(&parsed)?;
        let pooled = extra(&pooling, "1_Pooling/config.json")?;
        let prompted = extra(&prompts, "config_sentence_transformers.json")?;
        let squashed = squashed(&extra(&modules, "modules.json")?)?;
        let recipe = Recipe { squashed, ..recipe(&parsed, &shape, &pooled, &prompted) };
        let mut front = Hashing::default();
        for part in [&config, &pooling, &prompts, &tokenizer, &modules] {
            front.add(ContentHash::of(part).bytes());
        }
        Ok(Self { folder: folder.to_owned(), shape, recipe, front: front.done(), tokenizer })
    }

    #[must_use]
    pub fn weights(&self) -> PathBuf {
        self.folder.join("model.safetensors")
    }

    pub fn weighed(&self, files: &dyn Files, deadline: Deadline) -> Result<ContentHash, Unfit> {
        let path = self.weights();
        let length = files.length(&path)?;
        let mut hashing = Hashing::default();
        let mut from = 0;
        while from < length {
            let piece = files.read(&path, from, PIECE.min(length - from), deadline)?;
            hashing.add(&piece);
            from += PIECE;
        }
        Ok(hashing.done())
    }
}

fn whole(files: &dyn Files, path: &Path, deadline: Deadline) -> Result<Vec<u8>, Failure> {
    let length = files.length(path)?;
    files.read(path, 0, length, deadline)
}

fn optional(files: &dyn Files, path: &Path, deadline: Deadline) -> Result<Vec<u8>, Failure> {
    match whole(files, path, deadline) {
        Err(Failure::Missing(_)) => Ok(Vec::new()),
        other => other,
    }
}

fn extra(bytes: &[u8], name: &'static str) -> Result<Value, Unfit> {
    if bytes.is_empty() { Ok(Value::Null) } else { json(bytes).ok_or(Unfit::Extra(name)) }
}

fn json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes).ok()
}

fn count(config: &Value, key: &str) -> Option<u64> {
    config.get(key).and_then(Value::as_u64)
}

fn needed(config: &Value, key: &str) -> Result<usize, Unfit> {
    count(config, key).map(far).ok_or_else(|| Unfit::Config(format!("lacks `{key}`")))
}

fn real(config: &Value, keys: &[&str], otherwise: f64) -> f64 {
    keys.iter().find_map(|key| config.get(*key).and_then(Value::as_f64)).unwrap_or(otherwise)
}

fn small(config: &Value, keys: &[&str]) -> Option<f32> {
    keys.iter().find_map(|key| config.get(*key)?.as_number()?.to_string().parse().ok())
}

fn shape(config: &Value) -> Result<Shape, Unfit> {
    let named = config.get("model_type").and_then(Value::as_str).unwrap_or_default();
    let family = match named {
        "qwen3" | "bidirectional_pplx_qwen3" => Family::Qwen3,
        "modernbert" => Family::ModernBert,
        "bert" | "roberta" | "xlm-roberta" => Family::Bert,
        other => return Err(Unfit::Family(other.to_owned())),
    };
    let (layers, hidden) = (needed(config, "num_hidden_layers")?, needed(config, "hidden_size")?);
    let heads = needed(config, "num_attention_heads")?.max(1);
    Ok(Shape {
        family,
        layers,
        hidden,
        heads,
        kv_heads: count(config, "num_key_value_heads").map_or(heads, far).max(1),
        head_dim: count(config, "head_dim").map_or(hidden / heads, far),
        eps: small(config, &["rms_norm_eps", "norm_eps", "layer_norm_eps"]).unwrap_or(1e-5),
        theta_full: real(config, &["global_rope_theta", "rope_theta"], 10_000.0),
        theta_near: real(config, &["local_rope_theta", "rope_theta"], 10_000.0),
        window: count(config, "local_attention").map_or(0, far),
        full: (0..layers).map(|layer| full(config, layer)).collect(),
        pad: count(config, "pad_token_id").map_or(0, |pad| thin(far(pad))),
        causal: family == Family::Qwen3
            && config.get("use_bidirectional_attention").and_then(Value::as_bool) != Some(true),
    })
}

fn full(config: &Value, layer: usize) -> bool {
    let kinds = config.get("layer_types").and_then(Value::as_array);
    if let Some(kind) = kinds.and_then(|kinds| kinds.get(layer)) {
        return kind.as_str() != Some("sliding_attention");
    }
    count(config, "global_attn_every_n_layers").is_none_or(|every| layer.is_multiple_of(far(every.max(1))))
}

fn ranked(config: &Value) -> bool {
    let named = config.get("architectures").and_then(Value::as_array).into_iter().flatten();
    named.filter_map(Value::as_str).any(|name| name.ends_with("ForSequenceClassification"))
}

fn recipe(config: &Value, shape: &Shape, stated: &Value, prompts: &Value) -> Recipe {
    let set = |key: &str| stated.get(key).and_then(Value::as_bool).unwrap_or(false);
    let classifier = config.get("classifier_pooling").and_then(Value::as_str);
    let pooling = if set("pooling_mode_lasttoken") || (stated.is_null() && shape.family == Family::Qwen3) {
        Pooling::Last
    } else if set("pooling_mode_cls_token") || (stated.is_null() && classifier == Some("cls")) {
        Pooling::First
    } else {
        Pooling::Mean
    };
    let prompt = |key: &str| prompts.pointer(&format!("/prompts/{key}")).and_then(Value::as_str).unwrap_or_default();
    let ranks = ranked(config);
    let width = stated.get("word_embedding_dimension").and_then(Value::as_u64).filter(|width| *width > 0);
    let width = width.unwrap_or_else(|| wide(shape.hidden));
    Recipe {
        pooling,
        ranks,
        width: if ranks { 1 } else { thin(far(kept(config, width))) },
        pooled: thin(far(width)),
        squashed: false,
        most_tokens: thin(far(reach(config, shape).min(MOST_TOKENS))),
        query: prompt("query").to_owned(),
        passage: prompt("document").to_owned(),
    }
}

/// The dimensions kept of a vector `width` wide: all of them, or of a model wider than `MOST_WIDTH` the most it
/// declares it was trained to be cut to that are no more.
fn kept(config: &Value, width: u64) -> u64 {
    let declared = config.get("matryoshka_dimensions").and_then(Value::as_array).into_iter().flatten();
    let fitting = declared.filter_map(Value::as_u64).filter(|kept| (1..=MOST_WIDTH.min(width)).contains(kept)).max();
    if width > MOST_WIDTH { fitting.unwrap_or(width) } else { width }
}

/// Whether the steps after the transformer squash the pooled state; a step that cannot be run is refused.
fn squashed(modules: &Value) -> Result<bool, Unfit> {
    let mut squashed = false;
    for module in modules.as_array().into_iter().flatten() {
        let named = module.get("type").and_then(Value::as_str).unwrap_or_default();
        match named.rsplit('.').next().unwrap_or_default() {
            "Transformer" | "Pooling" | "Normalize" => {}
            "FlexibleQuantizer" => squashed = true,
            _ => return Err(Unfit::Module(named.to_owned())),
        }
    }
    Ok(squashed)
}

fn reach(config: &Value, shape: &Shape) -> u64 {
    let places = count(config, "max_position_embeddings").unwrap_or(512);
    if shape.family == Family::Bert { places.saturating_sub(u64::from(shape.pad) + 1) } else { places }
}

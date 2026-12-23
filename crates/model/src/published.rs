use std::path::{Path, PathBuf};

use serde_json::Value;
use sift_core::num::{far, thin, wide};
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::formula::{MOST_TOKENS, RANKING_TOKENS};
use crate::reading::whole;
use crate::unfit::Unfit;

const MOST_MODEL_LAYERS: u64 = 1024;
const MOST_HIDDEN: u64 = 1 << 16;
const MOST_HEADS: u64 = 1024;
const MOST_HEAD_WIDTH: usize = 1024;
const LEAST_TURNING_BASE: f64 = 1.0;
const DECODER_BIASES: [&str; 1] = ["attention_bias"];
const ENCODER_BIASES: [&str; 3] = ["attention_bias", "mlp_bias", "norm_bias"];
const RANKING_BIASES: [&str; 1] = ["classifier_bias"];
const POOLING_FILE: &str = "1_Pooling/config.json";
const WAY_FLAGS: &str = "pooling_mode_";
const WAY_WORD: &str = "pooling_mode";
const MEAN: [&str; 2] = ["pooling_mode_mean_tokens", "mean"];
const KNOWN_STEPS: [&str; 3] = ["Transformer", "Pooling", "Normalize"];
const ACTIVATION: &str = "gelu";
const DECODER_ACTIVATION: &str = "silu";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Qwen3,
    ModernBert,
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
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub ranks: bool,
    pub pooled: u32,
    pub most_tokens: u32,
    pub query: String,
    pub passage: String,
}

pub struct Published {
    pub folder: PathBuf,
    pub shape: Shape,
    pub recipe: Recipe,
    pub tokenizer: Vec<u8>,
}

impl Published {
    pub fn open(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let config = whole(files, &folder.join("config.json"), deadline)?;
        let pooling = optional(files, &folder.join("1_Pooling").join("config.json"), deadline)?;
        let prompts = optional(files, &folder.join("config_sentence_transformers.json"), deadline)?;
        let modules = optional(files, &folder.join("modules.json"), deadline)?;
        let tokenizer = whole(files, &folder.join("tokenizer.json"), deadline)?;
        let parsed = json(&config).map_err(|error| Unfit::Config(format!("is not JSON: {error}")))?;
        let shape = shape(&parsed)?;
        let pooled = extra(&pooling, POOLING_FILE)?;
        let prompted = extra(&prompts, "config_sentence_transformers.json")?;
        known_steps(&extra(&modules, "modules.json")?)?;
        let recipe = recipe(&parsed, &shape, &pooled, &prompted)?;
        Ok(Self { folder: folder.to_owned(), shape, recipe, tokenizer })
    }

    #[must_use]
    pub fn weights(&self) -> PathBuf {
        self.folder.join("model.safetensors")
    }
}

fn optional(files: &dyn Files, path: &Path, deadline: Deadline) -> Result<Vec<u8>, Failure> {
    match whole(files, path, deadline) {
        Err(Failure::Missing(_)) => Ok(Vec::new()),
        other => other,
    }
}

fn extra(bytes: &[u8], name: &'static str) -> Result<Value, Unfit> {
    if bytes.is_empty() {
        Ok(Value::Null)
    } else {
        json(bytes).map_err(|error| Unfit::Extra { name, reason: error.to_string() })
    }
}

fn json(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(bytes)
}

fn lacking(key: &str) -> Unfit {
    Unfit::Config(format!("lacks `{key}`"))
}

fn count(config: &Value, key: &str) -> Option<u64> {
    config.get(key).and_then(Value::as_u64)
}

fn needed(config: &Value, key: &str, most: u64) -> Result<usize, Unfit> {
    let found = count(config, key).ok_or_else(|| lacking(key))?;
    if (1..=most).contains(&found) {
        return Ok(far(found));
    }
    Err(Unfit::Config(format!("has a `{key}` of {found}, where 1 to {most} can be run")))
}

fn turn(config: &Value, pointer: &str) -> Result<f64, Unfit> {
    let named = pointer.trim_start_matches('/').replace('/', ".");
    let base = config.pointer(pointer).and_then(Value::as_f64).ok_or_else(|| lacking(&named))?;
    if base >= LEAST_TURNING_BASE {
        return Ok(base);
    }
    Err(Unfit::Config(format!("has a `{named}` of {base}, where a number from {LEAST_TURNING_BASE} on can be run")))
}

fn small(config: &Value, key: &str) -> Result<f32, Unfit> {
    let found = config.get(key).ok_or_else(|| lacking(key))?;
    let parsed = found.as_number().map(|number| number.to_string().parse::<f32>());
    match parsed {
        Some(Ok(value)) if value.is_finite() && value > 0.0 => Ok(value),
        _ => Err(Unfit::Config(format!("has a `{key}` that is not a number a model can use"))),
    }
}

fn require(config: &Value, key: &str, written: &str) -> Result<(), Unfit> {
    match config.get(key) {
        Some(found) if found.as_str() != Some(written) => {
            Err(Unfit::Config(format!("has a `{key}` of {found}, where sift writes \"{written}\" alone")))
        }
        Some(_) | None => Ok(()),
    }
}

fn refuse_biases(config: &Value, keys: &[&str]) -> Result<(), Unfit> {
    let set = |key: &str| !matches!(config.get(key), None | Some(Value::Null | Value::Bool(false)));
    let Some(key) = keys.iter().find(|key| set(key)) else { return Ok(()) };
    Err(Unfit::Config(format!("sets `{key}`, where sift writes a model without such biases alone")))
}

const TURNED_PLAINLY: &str = "default";
const TURNING_RULES: [&str; 5] = [
    "/rope_parameters/rope_type",
    "/rope_parameters/full_attention/rope_type",
    "/rope_parameters/sliding_attention/rope_type",
    "/rope_scaling/rope_type",
    "/rope_scaling/type",
];

fn turned_plainly(config: &Value) -> Result<(), Unfit> {
    let rules = TURNING_RULES.iter().filter_map(|pointer| config.pointer(pointer).and_then(Value::as_str));
    let other = rules.into_iter().find(|rule| *rule != TURNED_PLAINLY);
    other.map_or(Ok(()), |rule| {
        Err(Unfit::Config(format!("turns its positions by the rule `{rule}`, which sift cannot write: only `default`")))
    })
}

struct Sizes {
    layers: usize,
    hidden: usize,
    heads: usize,
}

fn sizes(config: &Value) -> Result<Sizes, Unfit> {
    let layers = needed(config, "num_hidden_layers", MOST_MODEL_LAYERS)?;
    let hidden = needed(config, "hidden_size", MOST_HIDDEN)?;
    let heads = needed(config, "num_attention_heads", MOST_HEADS)?;
    Ok(Sizes { layers, hidden, heads })
}

fn family(config: &Value) -> Result<Family, Unfit> {
    match config.get("model_type").and_then(Value::as_str).unwrap_or_default() {
        "qwen3" => Ok(Family::Qwen3),
        "modernbert" => Ok(Family::ModernBert),
        other => Err(Unfit::Family(other.to_owned())),
    }
}

fn shape(config: &Value) -> Result<Shape, Unfit> {
    let family = family(config)?;
    let sizes = sizes(config)?;
    turned_plainly(config)?;
    match family {
        Family::Qwen3 => decoder(config, &sizes),
        Family::ModernBert => encoder(config, &sizes),
    }
}

struct KeyedSize<'a> {
    key: &'a str,
    size: usize,
}

fn require_divisor(whole: &KeyedSize<'_>, by: &KeyedSize<'_>) -> Result<(), Unfit> {
    if whole.size.is_multiple_of(by.size) {
        return Ok(());
    }
    let (whole, by) = (format!("`{}` of {}", whole.key, whole.size), format!("`{}` of {}", by.key, by.size));
    Err(Unfit::Config(format!("has a {whole}, which its {by} does not divide")))
}

fn head_width(found: usize) -> Result<usize, Unfit> {
    if (2..=MOST_HEAD_WIDTH).contains(&found) && found.is_multiple_of(2) {
        return Ok(found);
    }
    let range = format!("an even number from 2 to {MOST_HEAD_WIDTH}");
    Err(Unfit::Config(format!("has heads of {found} values each, where {range} can be run")))
}

fn decoder(config: &Value, sizes: &Sizes) -> Result<Shape, Unfit> {
    if config.get("use_bidirectional_attention").and_then(Value::as_bool) != Some(true) {
        return Err(Unfit::Causal);
    }
    require(config, "hidden_act", DECODER_ACTIVATION)?;
    refuse_biases(config, &DECODER_BIASES)?;
    let kv_heads = needed(config, "num_key_value_heads", MOST_HEADS)?;
    let heads = KeyedSize { key: "num_attention_heads", size: sizes.heads };
    require_divisor(&heads, &KeyedSize { key: "num_key_value_heads", size: kv_heads })?;
    let head_dim = count(config, "head_dim").ok_or_else(|| lacking("head_dim"))?;
    let theta = turn(config, "/rope_theta")?;
    Ok(Shape {
        family: Family::Qwen3,
        layers: sizes.layers,
        hidden: sizes.hidden,
        heads: sizes.heads,
        kv_heads,
        head_dim: head_width(far(head_dim))?,
        eps: small(config, "rms_norm_eps")?,
        theta_full: theta,
        theta_near: theta,
        window: 0,
        full: vec![true; sizes.layers],
    })
}

fn encoder(config: &Value, sizes: &Sizes) -> Result<Shape, Unfit> {
    require(config, "hidden_activation", ACTIVATION)?;
    refuse_biases(config, &ENCODER_BIASES)?;
    let hidden = KeyedSize { key: "hidden_size", size: sizes.hidden };
    require_divisor(&hidden, &KeyedSize { key: "num_attention_heads", size: sizes.heads })?;
    Ok(Shape {
        family: Family::ModernBert,
        layers: sizes.layers,
        hidden: sizes.hidden,
        heads: sizes.heads,
        kv_heads: sizes.heads,
        head_dim: head_width(sizes.hidden.div_euclid(sizes.heads))?,
        eps: small(config, "norm_eps")?,
        theta_full: turn(config, "/rope_parameters/full_attention/rope_theta")?,
        theta_near: turn(config, "/rope_parameters/sliding_attention/rope_theta")?,
        window: needed(config, "local_attention", MOST_TOKENS)?,
        full: layer_kinds(config, sizes.layers)?,
    })
}

fn layer_kinds(config: &Value, layers: usize) -> Result<Vec<bool>, Unfit> {
    let listed = config.get("layer_types").and_then(Value::as_array).ok_or_else(|| lacking("layer_types"))?;
    let full = |kind: &Value| match kind.as_str() {
        Some("full_attention") => Some(true),
        Some("sliding_attention") => Some(false),
        Some(_) | None => None,
    };
    let kinds = if listed.len() == layers { listed.iter().map(full).collect::<Option<Vec<bool>>>() } else { None };
    kinds.ok_or_else(|| {
        Unfit::Config(format!("has `layer_types` that do not name {layers} layers of full or sliding attention"))
    })
}

fn ranked(config: &Value) -> bool {
    let named = config.get("architectures").and_then(Value::as_array).into_iter().flatten();
    named.filter_map(Value::as_str).any(|name| name.ends_with("ForSequenceClassification"))
}

fn ways_stated(stated: &Value) -> Vec<&str> {
    let set = |(key, value): (&String, &Value)| key.starts_with(WAY_FLAGS) && value.as_bool() == Some(true);
    let flags = stated.as_object().into_iter().flatten().filter(|entry| set(*entry)).map(|(key, _)| key.as_str());
    flags.chain(stated.get(WAY_WORD).and_then(Value::as_str)).collect()
}

fn pooled_by_mean(ways: &[&str]) -> Result<(), Unfit> {
    if ways.is_empty() {
        return Err(Unfit::Unpooled);
    }
    let other: Vec<&str> = ways.iter().copied().filter(|way| !MEAN.contains(way)).collect();
    if other.is_empty() { Ok(()) } else { Err(Unfit::Pooled(other.join(" and "))) }
}

fn recipe(config: &Value, shape: &Shape, stated: &Value, prompts: &Value) -> Result<Recipe, Unfit> {
    let ranks = ranked(config);
    let classified: Vec<&str> = config.get("classifier_pooling").and_then(Value::as_str).into_iter().collect();
    if ranks {
        require(config, "classifier_activation", ACTIVATION)?;
        refuse_biases(config, &RANKING_BIASES)?;
    }
    pooled_by_mean(&if ranks { classified } else { ways_stated(stated) })?;
    let prompt = |key: &str| prompts.pointer(&format!("/prompts/{key}")).and_then(Value::as_str).unwrap_or_default();
    let ceiling = if ranks { u64::from(RANKING_TOKENS) } else { MOST_TOKENS };
    let width = stated.get("word_embedding_dimension").and_then(Value::as_u64).filter(|width| *width > 0);
    let places = wide(needed(config, "max_position_embeddings", u64::from(u32::MAX))?);
    Ok(Recipe {
        ranks,
        pooled: thin(far(width.unwrap_or_else(|| wide(shape.hidden)))),
        most_tokens: thin(far(places.min(ceiling))),
        query: prompt("query").to_owned(),
        passage: prompt("document").to_owned(),
    })
}

fn known_steps(modules: &Value) -> Result<(), Unfit> {
    let named = modules.as_array().into_iter().flatten().map(|module| module.get("type").and_then(Value::as_str));
    let known = |step: &&str| KNOWN_STEPS.contains(&step.rsplit('.').next().unwrap_or_default());
    let unknown = named.map(Option::unwrap_or_default).find(|step| !known(step));
    unknown.map_or(Ok(()), |step| Err(Unfit::Module(step.to_owned())))
}

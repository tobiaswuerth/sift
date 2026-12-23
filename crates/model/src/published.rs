use std::path::{Path, PathBuf};

use serde_json::Value;
use sift_core::hash::{ContentHash, Hashing};
use sift_core::num::{far, thin, wide};
use sift_core::time::Deadline;
use sift_store::failure::Failure;
use sift_store::files::Files;

use crate::formula::{MOST_TOKENS, MOST_WIDTH, RANKING_TOKENS};
use crate::reading::{hashed, whole};
use crate::unfit::Unfit;

const MOST_MODEL_LAYERS: u64 = 1024;
const MOST_HIDDEN: u64 = 1 << 16;
const MOST_HEADS: u64 = 1024;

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
    pub causal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub pooling: Pooling,
    pub ranks: bool,
    pub width: u32,
    pub pooled: u32,
    pub squashed: bool,
    pub most_tokens: u32,
    pub query: String,
    pub passage: String,
}

pub struct Published {
    pub folder: PathBuf,
    pub shape: Shape,
    pub recipe: Recipe,
    pub front: ContentHash,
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
        let pooled = extra(&pooling, "1_Pooling/config.json")?;
        let prompted = extra(&prompts, "config_sentence_transformers.json")?;
        let squashed = squashed(&extra(&modules, "modules.json")?)?;
        let recipe = Recipe { squashed, ..recipe(&parsed, &shape, &pooled, &prompted)? };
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
        Ok(hashed(files, &self.weights(), deadline)?)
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

fn count(config: &Value, key: &str) -> Option<u64> {
    config.get(key).and_then(Value::as_u64)
}

fn needed(config: &Value, key: &str, most: u64) -> Result<usize, Unfit> {
    let found = count(config, key).ok_or_else(|| Unfit::Config(format!("lacks `{key}`")))?;
    if found > most {
        return Err(Unfit::Config(format!("has a `{key}` of {found}, above the {most} that can be run")));
    }
    Ok(far(found))
}

fn real(config: &Value, keys: &[&str], otherwise: f64) -> f64 {
    keys.iter().find_map(|key| config.get(*key).and_then(Value::as_f64)).unwrap_or(otherwise)
}

const TURNED_PLAINLY: &str = "default";
const TURNING_RULES: [&str; 5] = [
    "/rope_parameters/rope_type",
    "/rope_parameters/full_attention/rope_type",
    "/rope_parameters/sliding_attention/rope_type",
    "/rope_scaling/rope_type",
    "/rope_scaling/type",
];

fn theta(config: &Value, layer: &str, keys: &[&str], otherwise: f64) -> f64 {
    let by_layer = format!("/rope_parameters/{layer}/rope_theta");
    let stated = [by_layer.as_str(), "/rope_parameters/rope_theta"];
    let found = stated.into_iter().find_map(|pointer| config.pointer(pointer).and_then(Value::as_f64));
    found.unwrap_or_else(|| real(config, keys, otherwise))
}

fn turned_plainly(config: &Value) -> Result<(), Unfit> {
    let rules = TURNING_RULES.iter().filter_map(|pointer| config.pointer(pointer).and_then(Value::as_str));
    let other = rules.into_iter().find(|rule| *rule != TURNED_PLAINLY);
    other.map_or(Ok(()), |rule| {
        Err(Unfit::Config(format!("turns its positions by the rule `{rule}`, which sift cannot write: only `default`")))
    })
}

fn shape(config: &Value) -> Result<Shape, Unfit> {
    let named = config.get("model_type").and_then(Value::as_str).unwrap_or_default();
    let family = match named {
        "qwen3" | "bidirectional_pplx_qwen3" => Family::Qwen3,
        "modernbert" => Family::ModernBert,
        "bert" | "roberta" | "xlm-roberta" => Family::Bert,
        other => return Err(Unfit::Family(other.to_owned())),
    };
    let (layers, hidden) =
        (needed(config, "num_hidden_layers", MOST_MODEL_LAYERS)?, needed(config, "hidden_size", MOST_HIDDEN)?);
    let heads = needed(config, "num_attention_heads", MOST_HEADS)?.max(1);
    turned_plainly(config)?;
    Ok(Shape {
        family,
        layers,
        hidden,
        heads,
        kv_heads: count(config, "num_key_value_heads").map_or(heads, far).max(1),
        head_dim: count(config, "head_dim").map_or_else(|| hidden.div_euclid(heads), far),
        eps: small(config, &["rms_norm_eps", "norm_eps", "layer_norm_eps"])?.unwrap_or(1e-5),
        theta_full: theta(config, "full_attention", &["global_rope_theta", "rope_theta"], 10_000.0),
        theta_near: theta(config, "sliding_attention", &["local_rope_theta", "rope_theta"], 10_000.0),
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

fn recipe(config: &Value, shape: &Shape, stated: &Value, prompts: &Value) -> Result<Recipe, Unfit> {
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
    let ceiling = if ranks { u64::from(RANKING_TOKENS) } else { MOST_TOKENS };
    let width = stated.get("word_embedding_dimension").and_then(Value::as_u64).filter(|width| *width > 0);
    let width = width.unwrap_or_else(|| wide(shape.hidden));
    Ok(Recipe {
        pooling,
        ranks,
        width: if ranks { 1 } else { thin(far(kept(config, width))) },
        pooled: thin(far(width)),
        squashed: false,
        most_tokens: thin(far(reach(config, shape)?.min(ceiling))),
        query: prompt("query").to_owned(),
        passage: prompt("document").to_owned(),
    })
}

fn kept(config: &Value, width: u64) -> u64 {
    let declared = config.get("matryoshka_dimensions").and_then(Value::as_array).into_iter().flatten();
    let fitting = declared.filter_map(Value::as_u64).filter(|kept| (1..=MOST_WIDTH.min(width)).contains(kept)).max();
    if width > MOST_WIDTH { fitting.unwrap_or(width) } else { width }
}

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

fn reach(config: &Value, shape: &Shape) -> Result<u64, Unfit> {
    let places = count(config, "max_position_embeddings").unwrap_or(512);
    if shape.family != Family::Bert {
        return Ok(places);
    }
    places.checked_sub(u64::from(shape.pad)).and_then(|rest| rest.checked_sub(1)).ok_or_else(|| {
        Unfit::Config(format!(
            "has a `max_position_embeddings` of {places}, which does not hold its pad index {}",
            shape.pad
        ))
    })
}

fn small(config: &Value, keys: &[&str]) -> Result<Option<f32>, Unfit> {
    let Some((key, found)) = keys.iter().find_map(|key| config.get(*key).map(|found| (*key, found))) else {
        return Ok(None);
    };
    let parsed = found.as_number().map(|number| number.to_string().parse::<f32>());
    match parsed {
        Some(Ok(value)) if value.is_finite() && value > 0.0 => Ok(Some(value)),
        _ => Err(Unfit::Config(format!("has a `{key}` that is not a number a model can use"))),
    }
}

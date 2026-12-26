use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use sift_core::num::{far, thin, wide};
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::formula::{MOST_TOKENS, RANKING_TOKENS};
use crate::source::{MOST_SETTINGS, ModelFolder};
use crate::tokens::MOST_TOKENIZER;
use crate::unfit::{Unfit, piece};
use crate::wrapping::{
    CUT_SIDE, DEFAULT_PROMPT, EMBEDDED_WIDTH, MODULES_FILE, OLDER_WIDTH, OTHER_PASSAGE, PASSAGE_PROMPT, POOLING_FILE,
    PROMPT_POOLED, PROMPTS_FILE, Prompting, Prompts, QUERY_PROMPT, SIMILARITY, TOKENS_FILE, agreed_passage,
    agreed_width, held_prompt, no_width, prompts_not_averaged, prompts_of_a_ranker, require_cosine, require_mean,
    require_no_prompts, require_right_side, require_sides, require_step, setting,
};

const MOST_MODEL_LAYERS: u64 = 1024;
const MOST_HIDDEN: u64 = 1 << 16;
pub(crate) const MOST_HEADS: u64 = 1024;
const MOST_HEAD_WIDTH: usize = 1024;
const DECODER_BIASES: [&str; 1] = ["attention_bias"];
const ENCODER_BIASES: [&str; 3] = ["attention_bias", "mlp_bias", "norm_bias"];
const RANKING_BIASES: [&str; 1] = ["classifier_bias"];
const LEAST_TURNING_BASE: f64 = 1.0;
const WAY_FLAGS: &str = "pooling_mode_";
const WAY_WORD: &str = "pooling_mode";
const ACTIVATION: &str = "gelu";
const DECODER_ACTIVATION: &str = "silu";
pub(crate) const CONFIG_FILE: &str = "config.json";
pub(crate) const TOKENIZER_FILE: &str = "tokenizer.json";
const FULL_ATTENTION: &str = "full_attention";
const SLIDING_ATTENTION: &str = "sliding_attention";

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
        let source = ModelFolder { files, folder, deadline };
        let config = source.read(CONFIG_FILE, MOST_SETTINGS)?;
        let (pooling, wrapped) = (settings(&source, POOLING_FILE)?, settings(&source, PROMPTS_FILE)?);
        let (modules, tokens) = (settings(&source, MODULES_FILE)?, settings(&source, TOKENS_FILE)?);
        let tokenizer = source.read(TOKENIZER_FILE, MOST_TOKENIZER)?;
        let parsed = json(&config).map_err(|error| Unfit::Config(format!("is not JSON: {error}")))?;
        let shape = shape(&parsed)?;
        let steps = steps(&modules);
        steps.iter().try_for_each(|step| require_step(step))?;
        if !ranked(&parsed) {
            require_cosine(word(&wrapped, SIMILARITY), &steps)?;
        }
        require_right_side(word(&tokens, CUT_SIDE))?;
        let recipe = recipe(&parsed, &shape, &pooling, &prompted(&wrapped)?)?;
        Ok(Self { folder: folder.to_owned(), shape, recipe, tokenizer })
    }

    #[must_use]
    pub fn weights(&self) -> PathBuf {
        self.folder.join("model.safetensors")
    }
}

fn settings(source: &ModelFolder<'_>, name: &'static str) -> Result<Value, Unfit> {
    let read = |held: Vec<u8>| json(&held).map_err(|error| Unfit::Extra { name, reason: error.to_string() });
    source.optional(name)?.map_or(Ok(Value::Null), read)
}

pub(crate) fn is_family(source: &ModelFolder<'_>, family: &str) -> Result<bool, Unfit> {
    let config = source.read(CONFIG_FILE, MOST_SETTINGS)?;
    let parsed = json(&config).map_err(|error| Unfit::Config(format!("is not JSON: {error}")))?;
    Ok(parsed.get("model_type").and_then(Value::as_str) == Some(family))
}

pub(crate) fn json(bytes: &[u8]) -> Result<Value, serde_json::Error> {
    serde_json::from_slice(bytes)
}

fn lacking(key: &str) -> Unfit {
    Unfit::Config(format!("lacks `{key}`"))
}

fn other(key: &str, found: &Value, needed: &str) -> Unfit {
    Unfit::Config(format!("has a `{key}` of {}, where {needed} is needed", piece(&found.to_string())))
}

fn stated<'a>(config: &'a Value, key: &str) -> Option<&'a Value> {
    config.get(key).filter(|value| !value.is_null())
}

fn whole(config: &Value, key: &str) -> Result<u64, Unfit> {
    let found = stated(config, key).ok_or_else(|| lacking(key))?;
    found.as_u64().ok_or_else(|| other(key, found, "a whole number without quotes or a point"))
}

pub(crate) fn needed(config: &Value, key: &str, most: u64) -> Result<usize, Unfit> {
    let found = whole(config, key)?;
    if (1..=most).contains(&found) {
        return Ok(far(found));
    }
    Err(Unfit::Config(format!("has a `{key}` of {found}, where 1 to {most} can be run")))
}

pub(crate) fn listed<'a>(config: &'a Value, key: &str) -> Result<&'a [Value], Unfit> {
    let found = stated(config, key).ok_or_else(|| lacking(key))?;
    found.as_array().map(Vec::as_slice).ok_or_else(|| other(key, found, "a list"))
}

pub(crate) fn word_at<'a>(config: &'a Value, pointer: &str) -> Option<&'a str> {
    config.pointer(pointer).and_then(Value::as_str)
}

pub(crate) fn turn(config: &Value, pointer: &str) -> Result<f64, Unfit> {
    let named = pointer.trim_start_matches('/').replace('/', ".");
    let found = config.pointer(pointer).filter(|value| !value.is_null()).ok_or_else(|| lacking(&named))?;
    let base = found.as_f64().ok_or_else(|| other(&named, found, "a number without quotes"))?;
    if base >= LEAST_TURNING_BASE {
        return Ok(base);
    }
    Err(Unfit::Config(format!("has a `{named}` of {base}, where a number from {LEAST_TURNING_BASE} on can be run")))
}

pub(crate) fn switched_on(config: &Value, key: &str) -> bool {
    let off = |value: &Value| value.as_bool() == Some(false) || value.as_u64() == Some(0);
    stated(config, key).is_some_and(|value| !off(value))
}

pub(crate) fn small(config: &Value, key: &str) -> Result<f32, Unfit> {
    let found = config.get(key).ok_or_else(|| lacking(key))?;
    let parsed = found.as_number().map(|number| number.to_string().parse::<f32>());
    match parsed {
        Some(Ok(value)) if value.is_finite() && value > 0.0 => Ok(value),
        _ => Err(Unfit::Config(format!("has a `{key}` that is not a number a model can use"))),
    }
}

pub(crate) fn require(config: &Value, key: &str, written: &str) -> Result<(), Unfit> {
    match config.get(key) {
        Some(found) if found.as_str() != Some(written) => {
            let shown = piece(&found.to_string());
            Err(Unfit::Config(format!("has a `{key}` of {shown}, where sift writes \"{written}\" alone")))
        }
        Some(_) | None => Ok(()),
    }
}

pub(crate) fn refuse_biases(config: &Value, keys: &[&str]) -> Result<(), Unfit> {
    let Some(key) = keys.iter().find(|key| switched_on(config, key)) else { return Ok(()) };
    Err(Unfit::Config(format!("sets `{key}`, where sift writes a model without such biases alone")))
}

pub(crate) struct KeyedSize<'a> {
    pub(crate) key: &'a str,
    pub(crate) size: usize,
}

pub(crate) fn require_divisor(whole: &KeyedSize<'_>, by: &KeyedSize<'_>) -> Result<(), Unfit> {
    if whole.size.is_multiple_of(by.size) {
        return Ok(());
    }
    let (whole, by) = (format!("`{}` of {}", whole.key, whole.size), format!("`{}` of {}", by.key, by.size));
    Err(Unfit::Config(format!("has a {whole}, which its {by} does not divide")))
}

const TURNED_PLAINLY: &str = "default";
const TURNING_RULES: [&str; 5] = [
    "/rope_parameters/rope_type",
    "/rope_parameters/full_attention/rope_type",
    "/rope_parameters/sliding_attention/rope_type",
    "/rope_scaling/rope_type",
    "/rope_scaling/type",
];

pub(crate) fn require_plain_turn(config: &Value) -> Result<(), Unfit> {
    let rules = TURNING_RULES.iter().filter_map(|pointer| config.pointer(pointer).and_then(Value::as_str));
    let other = rules.into_iter().find(|rule| *rule != TURNED_PLAINLY);
    other.map_or(Ok(()), |rule| {
        let rule = piece(rule);
        Err(Unfit::Config(format!("turns its positions by the rule `{rule}`, which sift cannot write: only `default`")))
    })
}

pub(crate) struct Sizes {
    pub(crate) layers: usize,
    pub(crate) hidden: usize,
    pub(crate) heads: usize,
}

pub(crate) fn sizes(config: &Value) -> Result<Sizes, Unfit> {
    let layers = needed(config, "num_hidden_layers", MOST_MODEL_LAYERS)?;
    let hidden = needed(config, "hidden_size", MOST_HIDDEN)?;
    let heads = needed(config, "num_attention_heads", MOST_HEADS)?;
    Ok(Sizes { layers, hidden, heads })
}

fn family(config: &Value) -> Result<Family, Unfit> {
    match config.get("model_type").and_then(Value::as_str).unwrap_or_default() {
        "qwen3" => Ok(Family::Qwen3),
        "modernbert" => Ok(Family::ModernBert),
        other => Err(Unfit::Family(piece(other))),
    }
}

fn shape(config: &Value) -> Result<Shape, Unfit> {
    let family = family(config)?;
    let sizes = sizes(config)?;
    require_plain_turn(config)?;
    match family {
        Family::Qwen3 => both_ways(config, &sizes),
        Family::ModernBert => encoder(config, &sizes),
    }
}

fn head_width(found: usize) -> Result<usize, Unfit> {
    if (2..=MOST_HEAD_WIDTH).contains(&found) && found.is_multiple_of(2) {
        return Ok(found);
    }
    let range = format!("an even number from 2 to {MOST_HEAD_WIDTH}");
    Err(Unfit::Config(format!("has heads of {found} values each, where {range} can be run")))
}

fn refuse_windows(config: &Value) -> Result<(), Unfit> {
    let whole = |kinds: &Value| {
        let listed = kinds.as_array().map(Vec::as_slice);
        listed.is_some_and(|each| each.iter().all(|kind| kind.as_str() == Some(FULL_ATTENTION)))
    };
    if !switched_on(config, "use_sliding_window") && stated(config, "layer_types").is_none_or(whole) {
        return Ok(());
    }
    Err(Unfit::Config(String::from("reads through a sliding window, where sift writes full attention alone")))
}

fn both_ways(config: &Value, sizes: &Sizes) -> Result<Shape, Unfit> {
    if config.get("use_bidirectional_attention").and_then(Value::as_bool) != Some(true) {
        return Err(Unfit::Causal);
    }
    decoder(config, sizes)
}

pub(crate) fn decoder(config: &Value, sizes: &Sizes) -> Result<Shape, Unfit> {
    require(config, "hidden_act", DECODER_ACTIVATION)?;
    refuse_biases(config, &DECODER_BIASES)?;
    refuse_windows(config)?;
    let kv_heads = needed(config, "num_key_value_heads", MOST_HEADS)?;
    let heads = KeyedSize { key: "num_attention_heads", size: sizes.heads };
    require_divisor(&heads, &KeyedSize { key: "num_key_value_heads", size: kv_heads })?;
    let head_dim = whole(config, "head_dim")?;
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
    let kinds = listed(config, "layer_types")?;
    let full = |kind: &Value| match kind.as_str() {
        Some(FULL_ATTENTION) => Some(true),
        Some(SLIDING_ATTENTION) => Some(false),
        Some(_) | None => None,
    };
    let kinds = if kinds.len() == layers { kinds.iter().map(full).collect::<Option<Vec<bool>>>() } else { None };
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

fn prompted(held: &Value) -> Result<Prompts, Unfit> {
    let none = Map::new();
    let unnamed = || setting(PROMPTS_FILE, "has `prompts` that are not named one by one");
    let named = stated(held, "prompts").map_or(Ok(&none), |named| named.as_object().ok_or_else(unnamed))?;
    let worded = named.iter().filter(|(_, text)| text.as_str().is_some_and(|text| !text.is_empty()));
    require_sides(&Prompting {
        stated: named.keys().map(String::as_str).collect(),
        worded: worded.map(|(name, _)| name.as_str()).collect(),
        chosen: word(held, DEFAULT_PROMPT),
    })?;
    let prompt = |key: &str| named.get(key).map(|found| held_prompt(key, found.as_str())).transpose();
    let passage = agreed_passage(prompt(PASSAGE_PROMPT)?, prompt(OTHER_PASSAGE)?)?;
    Ok(Prompts { query: prompt(QUERY_PROMPT)?.unwrap_or_default(), passage })
}

fn word<'a>(held: &'a Value, key: &str) -> Option<&'a str> {
    stated(held, key).map(|found| found.as_str().unwrap_or_default())
}

fn steps(modules: &Value) -> Vec<&str> {
    let named = modules.as_array().into_iter().flatten().map(|module| module.get("type").and_then(Value::as_str));
    named.map(Option::unwrap_or_default).collect()
}

fn stated_width(pooling: &Value, key: &str) -> Result<Option<u64>, Unfit> {
    let Some(found) = stated(pooling, key) else { return Ok(None) };
    let width = found.as_u64().ok_or_else(|| no_width(key, &found.to_string()))?;
    Ok(Some(width).filter(|width| *width > 0))
}

fn recipe(config: &Value, shape: &Shape, pooling: &Value, prompts: &Prompts) -> Result<Recipe, Unfit> {
    let ranks = ranked(config);
    let classified: Vec<&str> = config.get("classifier_pooling").and_then(Value::as_str).into_iter().collect();
    if ranks {
        require(config, "classifier_activation", ACTIVATION)?;
        refuse_biases(config, &RANKING_BIASES)?;
    }
    require_mean(&if ranks { classified } else { ways_stated(pooling) })?;
    let ceiling = if ranks { u64::from(RANKING_TOKENS) } else { MOST_TOKENS };
    let pooled = pooling.get(PROMPT_POOLED).and_then(Value::as_bool) != Some(false);
    if ranks {
        require_no_prompts(prompts, prompts_of_a_ranker())?;
    } else if !pooled {
        require_no_prompts(prompts, prompts_not_averaged())?;
    }
    let embedded = agreed_width(stated_width(pooling, EMBEDDED_WIDTH)?, stated_width(pooling, OLDER_WIDTH)?)?;
    let places = wide(needed(config, "max_position_embeddings", u64::from(u32::MAX))?);
    Ok(Recipe {
        ranks,
        pooled: embedded.unwrap_or_else(|| thin(shape.hidden)),
        most_tokens: thin(far(places.min(ceiling))),
        query: prompts.query.clone(),
        passage: prompts.passage.clone(),
    })
}

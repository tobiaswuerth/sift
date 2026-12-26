use std::fmt::Display;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sift_core::num::{far, wide};
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::published::{
    CONFIG_FILE, KeyedSize, Sizes, TOKENIZER_FILE, decoder, is_family, json, needed, refuse_biases, require,
    require_divisor, require_plain_turn, sizes, switched_on, turn,
};
use crate::published_reader::{DecoderShape, MOST_MERGE, MOST_PATCH, MOST_PICTURE, SIGHT_TURN_GRAIN, require_grain};
use crate::source::{MOST_SETTINGS, ModelFolder};
use crate::tokens::MOST_TOKENIZER;
use crate::unfit::Unfit;

const DESCRIBER_FAMILY: &str = "mistral3";
const DESCRIBER_BIASES: [&str; 1] = ["multimodal_projector_bias"];
const WORDS_SETTINGS: &str = "text_config";
const WORDS_FAMILY: &str = "qwen3";
const TOWER_SETTINGS: &str = "vision_config";
const TOWER_FAMILY: &str = "pixtral";
const TOWER_EPS: f32 = 1.0e-5;
const WHOLE_TOWER: i64 = -1;
const PROCESSING_FILE: &str = "processor_config.json";
const PICTURE_SETTINGS: &str = "image_processor";
const FULL_BYTE: f64 = 255.0;
const BYTE_SHARE_SLACK: f64 = 1.0e-6;
const TOWER_COLOURS: usize = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct TowerShape {
    pub layers: usize,
    pub hidden: usize,
    pub heads: usize,
    pub patch: usize,
    pub merge: usize,
    pub longest: usize,
    pub eps: f32,
    pub theta: f64,
    pub middle: [f32; TOWER_COLOURS],
    pub spread: [f32; TOWER_COLOURS],
}

#[derive(Clone, Debug, PartialEq)]
pub struct DescriberShape {
    pub decoder: DecoderShape,
    pub tower: TowerShape,
}

pub struct PublishedDescriber {
    pub folder: PathBuf,
    pub shape: DescriberShape,
    pub tokenizer: Vec<u8>,
}

struct Processing {
    longest: usize,
    middle: [f32; TOWER_COLOURS],
    spread: [f32; TOWER_COLOURS],
}

impl PublishedDescriber {
    pub fn open(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let source = ModelFolder { files, folder, deadline };
        let config = json(&source.read(CONFIG_FILE, MOST_SETTINGS)?);
        let config = config.map_err(|error| Unfit::Config(format!("is not JSON: {error}")))?;
        let stated = json(&source.read(PROCESSING_FILE, MOST_SETTINGS)?);
        let stated = stated.map_err(|error| Unfit::Extra { name: PROCESSING_FILE, reason: error.to_string() })?;
        let tokenizer = source.read(TOKENIZER_FILE, MOST_TOKENIZER)?;
        let shape = DescriberShape { decoder: writer(&config)?, tower: tower(&config, &stated)? };
        Ok(Self { folder: folder.to_owned(), shape, tokenizer })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        is_family(&ModelFolder { files, folder, deadline }, DESCRIBER_FAMILY)
    }

    #[must_use]
    pub fn weights(&self) -> PathBuf {
        self.folder.join("model.safetensors")
    }
}

fn part<'a>(config: &'a Value, key: &str) -> Result<&'a Value, Unfit> {
    let lacking = || Unfit::Config(format!("lacks `{key}`, the settings of one side of a describing model"));
    config.get(key).filter(|value| value.is_object()).ok_or_else(lacking)
}

fn writer(config: &Value) -> Result<DecoderShape, Unfit> {
    let words = part(config, WORDS_SETTINGS)?;
    require(words, "model_type", WORDS_FAMILY)?;
    require_plain_turn(words)?;
    let shape = decoder(words, &sizes(words)?)?;
    if !switched_on(words, "tie_word_embeddings") {
        let apart = "does not set `tie_word_embeddings`, where sift writes a describing model with one table of words";
        return Err(Unfit::Config(apart.to_owned()));
    }
    require_grain(shape.head_dim)?;
    Ok(DecoderShape {
        layers: shape.layers,
        hidden: shape.hidden,
        heads: shape.heads,
        kv_heads: shape.kv_heads,
        head_dim: shape.head_dim,
        eps: shape.eps,
        theta: shape.theta_full,
    })
}

fn tower(config: &Value, stated: &Value) -> Result<TowerShape, Unfit> {
    let vision = part(config, TOWER_SETTINGS)?;
    require(vision, "model_type", TOWER_FAMILY)?;
    require(vision, "hidden_act", "silu")?;
    require(config, "projector_hidden_act", "gelu")?;
    refuse_biases(config, &DESCRIBER_BIASES)?;
    require_plain_turn(vision)?;
    if config.get("vision_feature_layer").and_then(Value::as_i64).is_some_and(|layer| layer != WHOLE_TOWER) {
        let early = "takes its picture from an earlier layer than the last, where sift writes the whole picture side";
        return Err(Unfit::Config(early.to_owned()));
    }
    let Sizes { layers, hidden, heads } = sizes(vision)?;
    let width = KeyedSize { key: "hidden_size", size: hidden };
    require_divisor(&width, &KeyedSize { key: "num_attention_heads", size: heads })?;
    let head = hidden.div_euclid(heads);
    if !head.is_multiple_of(SIGHT_TURN_GRAIN) {
        let needed = format!("where a multiple of {SIGHT_TURN_GRAIN} is needed to place a patch by its row and column");
        return Err(Unfit::Config(format!("has a picture side whose heads are {head} wide, {needed}")));
    }
    let patch = needed(vision, "patch_size", MOST_PATCH)?;
    let merge = needed(config, "spatial_merge_size", MOST_MERGE)?;
    let theta = turn(vision, "/rope_theta")?;
    let Processing { longest, middle, spread } = processing(stated, [patch, merge])?;
    Ok(TowerShape { layers, hidden, heads, patch, merge, longest, eps: TOWER_EPS, theta, middle, spread })
}

const fn processed(what: String) -> Unfit {
    Unfit::Setting { name: PROCESSING_FILE, what }
}

fn three(pictures: &Value, key: &str) -> Result<[f32; TOWER_COLOURS], Unfit> {
    let unfit = |why: &dyn Display| {
        processed(format!("has an `{key}` that is no list of {TOWER_COLOURS} numbers above 0: {why}"))
    };
    let held = pictures.get(key).cloned().unwrap_or_default();
    let numbers: [f32; TOWER_COLOURS] = serde_json::from_value(held).map_err(|error| unfit(&error))?;
    let wrong = numbers.iter().find(|number| !(number.is_finite() && **number > 0.0));
    wrong.map_or(Ok(numbers), |number| Err(unfit(&format!("it holds {number}"))))
}

fn processing(stated: &Value, [patch, merge]: [usize; 2]) -> Result<Processing, Unfit> {
    let lacking = || processed(format!("lacks `{PICTURE_SETTINGS}`, by which a picture is made ready"));
    let pictures = stated.get(PICTURE_SETTINGS).filter(|value| value.is_object()).ok_or_else(lacking)?;
    for (held, key, wanted) in [(pictures, "patch_size", patch), (stated, "spatial_merge_size", merge)] {
        if held.get(key).and_then(Value::as_u64) != Some(wide(wanted)) {
            return Err(processed(format!("has a `{key}` other than the {wanted} of the model's settings")));
        }
    }
    let share = pictures.get("rescale_factor").and_then(Value::as_f64).unwrap_or(0.0);
    if share.mul_add(FULL_BYTE, -1.0).abs() > BYTE_SHARE_SLACK {
        return Err(processed(format!(
            "has a `rescale_factor` of {share}, where sift divides a colour by {FULL_BYTE}"
        )));
    }
    let longest = pictures.pointer("/size/longest_edge").and_then(Value::as_u64);
    let least = wide(patch.saturating_mul(merge));
    let longest = longest.filter(|edge| (least..=MOST_PICTURE).contains(edge)).map(far);
    let unfit = || processed(format!("has no `longest_edge` from one block of patches to {MOST_PICTURE} pixels"));
    Ok(Processing {
        longest: longest.ok_or_else(unfit)?,
        middle: three(pictures, "image_mean")?,
        spread: three(pictures, "image_std")?,
    })
}

use std::path::{Path, PathBuf};

use serde_json::Value;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::published::{
    CONFIG_FILE, KeyedSize, MOST_HEADS, Sizes, TOKENIZER_FILE, json, needed, refuse_biases, require, require_divisor,
    sizes, small, switched_on, turn,
};
use crate::source::{MOST_SETTINGS, ModelFolder};
use crate::tokens::MOST_TOKENIZER;
use crate::unfit::{Unfit, piece};

const READER_FAMILY: &str = "paddleocr_vl";
const READER_BIASES: [&str; 1] = ["use_bias"];
const MOST_READER_HEAD: u64 = 1024;
const SECTION_GRAIN: usize = 16;
const FIRST_SECTION_SHARE: usize = 8;
const SIGHT_SETTINGS: &str = "vision_config";
const SIGHT_ACT: &str = "gelu_pytorch_tanh";
const SIGHT_THETA: f64 = 10_000.0;
const SIGHT_TURN_GRAIN: usize = 4;
const MOST_PATCH: u64 = 64;
const MOST_MERGE: u64 = 8;
const MOST_PICTURE: u64 = 4096;

#[derive(Clone, Debug, PartialEq)]
pub struct SightShape {
    pub layers: usize,
    pub hidden: usize,
    pub heads: usize,
    pub patch: usize,
    pub side: usize,
    pub merge: usize,
    pub eps: f32,
    pub theta: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReaderShape {
    pub layers: usize,
    pub hidden: usize,
    pub heads: usize,
    pub kv_heads: usize,
    pub head_dim: usize,
    pub eps: f32,
    pub theta: f64,
    pub sight: SightShape,
}

impl ReaderShape {
    #[must_use]
    pub const fn sections(&self) -> [usize; 3] {
        let first = self.head_dim.div_euclid(FIRST_SECTION_SHARE);
        let rest = self.head_dim.div_euclid(2).saturating_sub(first).div_euclid(2);
        [first, rest, rest]
    }
}

pub struct PublishedReader {
    pub folder: PathBuf,
    pub shape: ReaderShape,
    pub tokenizer: Vec<u8>,
}

impl PublishedReader {
    pub fn open(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let source = ModelFolder { files, folder, deadline };
        let config = source.read(CONFIG_FILE, MOST_SETTINGS)?;
        let tokenizer = source.read(TOKENIZER_FILE, MOST_TOKENIZER)?;
        let parsed = json(&config).map_err(|error| Unfit::Config(format!("is not JSON: {error}")))?;
        Ok(Self { folder: folder.to_owned(), shape: shape(&parsed)?, tokenizer })
    }

    #[must_use]
    pub fn weights(&self) -> PathBuf {
        self.folder.join("model.safetensors")
    }
}

fn shape(config: &Value) -> Result<ReaderShape, Unfit> {
    let family = config.get("model_type").and_then(Value::as_str).unwrap_or_default();
    if family != READER_FAMILY {
        let family = piece(family);
        let wanted = format!("where a reading model that sift packs is of the kind `{READER_FAMILY}`");
        return Err(Unfit::Config(format!("is of the kind `{family}`, {wanted}")));
    }
    let sizes = sizes(config)?;
    let kv_heads = needed(config, "num_key_value_heads", MOST_HEADS)?;
    let head_dim = needed(config, "head_dim", MOST_READER_HEAD)?;
    let (heads, shared) = ("num_attention_heads", "num_key_value_heads");
    require_divisor(&KeyedSize { key: heads, size: sizes.heads }, &KeyedSize { key: shared, size: kv_heads })?;
    if !head_dim.is_multiple_of(SECTION_GRAIN) {
        let needed = format!("where a multiple of {SECTION_GRAIN} is needed to place a token by its three numbers");
        return Err(Unfit::Config(format!("has a `head_dim` of {head_dim}, {needed}")));
    }
    if !switched_on(config, "use_3d_rope") {
        let lacking = "does not set `use_3d_rope`, by which the tokens of a picture are placed";
        return Err(Unfit::Config(lacking.to_owned()));
    }
    refuse_biases(config, &READER_BIASES)?;
    require(config, "hidden_act", "silu")?;
    let (eps, theta) = (small(config, "rms_norm_eps")?, turn(config, "/rope_theta")?);
    let sight = sight(config)?;
    Ok(ReaderShape {
        layers: sizes.layers,
        hidden: sizes.hidden,
        heads: sizes.heads,
        kv_heads,
        head_dim,
        eps,
        theta,
        sight,
    })
}

fn sight(config: &Value) -> Result<SightShape, Unfit> {
    let Some(vision) = config.get(SIGHT_SETTINGS).filter(|value| value.is_object()) else {
        return Err(Unfit::Config(format!("lacks `{SIGHT_SETTINGS}`, the settings of its picture side")));
    };
    let sizes = sizes(vision)?;
    let patch = needed(vision, "patch_size", MOST_PATCH)?;
    let picture = needed(vision, "image_size", MOST_PICTURE)?;
    let merge = needed(vision, "spatial_merge_size", MOST_MERGE)?;
    require(vision, "hidden_act", SIGHT_ACT)?;
    let width = KeyedSize { key: "hidden_size", size: sizes.hidden };
    require_divisor(&width, &KeyedSize { key: "num_attention_heads", size: sizes.heads })?;
    let head = sizes.hidden.div_euclid(sizes.heads);
    if !head.is_multiple_of(SIGHT_TURN_GRAIN) {
        let needed = format!("where a multiple of {SIGHT_TURN_GRAIN} is needed to place a patch by its row and column");
        return Err(Unfit::Config(format!("has a picture side whose heads are {head} wide, {needed}")));
    }
    let eps = small(vision, "layer_norm_eps")?;
    let side = picture.div_euclid(patch);
    let Sizes { layers, hidden, heads } = sizes;
    Ok(SightShape { layers, hidden, heads, patch, side, merge, eps, theta: SIGHT_THETA })
}

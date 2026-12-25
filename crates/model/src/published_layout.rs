use std::path::{Path, PathBuf};

use serde_json::Value;
use sift_core::time::Deadline;
use sift_store::files::Files;

use crate::published::{CONFIG_FILE, is_family, json, listed, needed, require, small};
use crate::published_reader::PICTURING_FILE;
use crate::source::{MOST_SETTINGS, ModelFolder};
use crate::unfit::{Unfit, piece};

const LAYOUT_FAMILY: &str = "pp_doclayout_v4";
const BACKBONE_SETTINGS: &str = "backbone_config";
pub const LAYOUT_LEVELS: usize = 3;
pub const BOX_NUMBERS: usize = 10;
const STAGE_COUNT: usize = 4;
const STEM_COUNT: usize = 3;
const MOST_CHANNELS: u64 = 1 << 14;
const MOST_LAYOUT_REPEATS: u64 = 64;
const MOST_QUERIES: u64 = 4096;
const MOST_LAYOUT_SIDE: u64 = 4096;
const NORM_EPS: f32 = 1.0e-5;
const PIXEL_SCALE: f64 = 255.0;
const BICUBIC: u64 = 3;

struct Worded {
    key: &'static str,
    written: &'static str,
}

const WORDED: [Worded; 3] = [
    Worded { key: "activation_function", written: "silu" },
    Worded { key: "encoder_activation_function", written: "gelu" },
    Worded { key: "decoder_activation_function", written: "relu" },
];

struct FixedCount {
    key: &'static str,
    count: usize,
}

const FIXED_COUNTS: [FixedCount; 5] = [
    FixedCount { key: "encoder_layers", count: 1 },
    FixedCount { key: "num_feature_levels", count: LAYOUT_LEVELS },
    FixedCount { key: "num_coords", count: BOX_NUMBERS },
    FixedCount { key: "deform_level", count: 1 },
    FixedCount { key: "positional_encoding_temperature", count: 10_000 },
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StageShape {
    pub input: usize,
    pub middle: usize,
    pub output: usize,
    pub blocks: usize,
    pub layers: usize,
    pub kernel: usize,
    pub downsample: bool,
    pub light: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LayoutShape {
    pub side: usize,
    pub stem: Vec<usize>,
    pub stages: Vec<StageShape>,
    pub strides: Vec<usize>,
    pub hidden: usize,
    pub heads: usize,
    pub inner: usize,
    pub layers: usize,
    pub decoder_inner: usize,
    pub points: usize,
    pub queries: usize,
    pub pointer: usize,
    pub fusion_steps: usize,
    pub damping: f32,
    pub warp_bins: usize,
    pub labels: Vec<String>,
}

pub struct PublishedLayout {
    pub folder: PathBuf,
    pub shape: LayoutShape,
}

impl PublishedLayout {
    pub fn open(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<Self, Unfit> {
        let source = ModelFolder { files, folder, deadline };
        let config = source.read(CONFIG_FILE, MOST_SETTINGS)?;
        let parsed = json(&config).map_err(|error| Unfit::Config(format!("is not JSON: {error}")))?;
        let picturing = source.read(PICTURING_FILE, MOST_SETTINGS)?;
        let stated = json(&picturing).map_err(|error| pictured(error.to_string()))?;
        Ok(Self { folder: folder.to_owned(), shape: shape(&parsed, side(&stated)?)? })
    }

    pub fn is_one(files: &dyn Files, folder: &Path, deadline: Deadline) -> Result<bool, Unfit> {
        is_family(&ModelFolder { files, folder, deadline }, LAYOUT_FAMILY)
    }

    #[must_use]
    pub fn weights(&self) -> PathBuf {
        self.folder.join("model.safetensors")
    }
}

const fn pictured(reason: String) -> Unfit {
    Unfit::Extra { name: PICTURING_FILE, reason }
}

fn far(size: u64) -> usize {
    usize::try_from(size).unwrap_or(usize::MAX)
}

fn sizes_of(config: &Value, key: &str, count: usize, most: u64) -> Result<Vec<usize>, Unfit> {
    let fitting = |one: &Value| one.as_u64().filter(|size| (1..=most).contains(size)).map(far);
    let read: Option<Vec<usize>> = listed(config, key)?.iter().map(fitting).collect();
    let wanted = || Unfit::Config(format!("has a `{key}` that is not a list of {count} sizes up to {most}"));
    read.filter(|sizes| sizes.len() == count).ok_or_else(wanted)
}

fn switches_of(config: &Value, key: &str, count: usize) -> Result<Vec<bool>, Unfit> {
    let read: Option<Vec<bool>> = listed(config, key)?.iter().map(Value::as_bool).collect();
    let wanted = || Unfit::Config(format!("has a `{key}` that is not a list of {count} switches"));
    read.filter(|switches| switches.len() == count).ok_or_else(wanted)
}

fn require_count(config: &Value, counted: &FixedCount) -> Result<(), Unfit> {
    let found = needed(config, counted.key, u64::MAX)?;
    if found == counted.count {
        return Ok(());
    }
    let (key, count) = (counted.key, counted.count);
    Err(Unfit::Config(format!("has a `{key}` of {found}, where sift writes {count} alone")))
}

fn require_eps(config: &Value, key: &str) -> Result<(), Unfit> {
    let eps = small(config, key)?;
    if (eps - NORM_EPS).abs() <= f32::EPSILON * NORM_EPS {
        return Ok(());
    }
    Err(Unfit::Config(format!("has a `{key}` of {eps}, where sift writes {NORM_EPS} alone")))
}

fn stages(backbone: &Value) -> Result<Vec<StageShape>, Unfit> {
    let wide = |key: &str| sizes_of(backbone, key, STAGE_COUNT, MOST_CHANNELS);
    let (inputs, middles, outputs) =
        (wide("stage_in_channels")?, wide("stage_mid_channels")?, wide("stage_out_channels")?);
    let few = |key: &str| sizes_of(backbone, key, STAGE_COUNT, MOST_LAYOUT_REPEATS);
    let (blocks, layers, kernels) = (few("stage_num_blocks")?, few("stage_numb_of_layers")?, few("stage_kernel_size")?);
    let downsamples = switches_of(backbone, "stage_downsample", STAGE_COUNT)?;
    let lights = switches_of(backbone, "stage_light_block", STAGE_COUNT)?;
    let stage = |at: usize| {
        Some(StageShape {
            input: *inputs.get(at)?,
            middle: *middles.get(at)?,
            output: *outputs.get(at)?,
            blocks: *blocks.get(at)?,
            layers: *layers.get(at)?,
            kernel: *kernels.get(at)?,
            downsample: *downsamples.get(at)?,
            light: *lights.get(at)?,
        })
    };
    Ok((0..STAGE_COUNT).filter_map(stage).collect())
}

fn labels(config: &Value) -> Result<Vec<String>, Unfit> {
    let lacking = || Unfit::Config(String::from("lacks `id2label`, the names of what it finds"));
    let listed = config.get("id2label").and_then(Value::as_object).ok_or_else(lacking)?;
    let name_at = |place: usize| listed.get(&place.to_string()).and_then(Value::as_str).map(str::to_owned);
    let names: Option<Vec<String>> = (0..listed.len()).map(name_at).collect();
    let odd = || Unfit::Config(String::from("has an `id2label` that does not name its classes from 0 on"));
    names.filter(|names| !names.is_empty()).ok_or_else(odd)
}

fn shape(config: &Value, side: usize) -> Result<LayoutShape, Unfit> {
    let family = config.get("model_type").and_then(Value::as_str).unwrap_or_default();
    if family != LAYOUT_FAMILY {
        let wanted = format!("where a layout model that sift packs is of the kind `{LAYOUT_FAMILY}`");
        return Err(Unfit::Config(format!("is of the kind `{}`, {wanted}", piece(family))));
    }
    WORDED.iter().try_for_each(|worded| require(config, worded.key, worded.written))?;
    FIXED_COUNTS.iter().try_for_each(|counted| require_count(config, counted))?;
    require_eps(config, "layer_norm_eps")?;
    require_eps(config, "batch_norm_eps")?;
    let lacking = || Unfit::Config(format!("lacks `{BACKBONE_SETTINGS}`"));
    let backbone = config.get(BACKBONE_SETTINGS).filter(|value| value.is_object()).ok_or_else(lacking)?;
    require(backbone, "hidden_act", "relu")?;
    let heads = needed(config, "decoder_attention_heads", MOST_LAYOUT_REPEATS)?;
    require_count(config, &FixedCount { key: "encoder_attention_heads", count: heads })?;
    let hidden = needed(config, "hidden_size", MOST_CHANNELS)?;
    require_count(config, &FixedCount { key: "encoder_hidden_dim", count: hidden })?;
    Ok(LayoutShape {
        side,
        stem: sizes_of(backbone, "stem_channels", STEM_COUNT, MOST_CHANNELS)?,
        stages: stages(backbone)?,
        strides: sizes_of(config, "feat_strides", LAYOUT_LEVELS, MOST_LAYOUT_REPEATS)?,
        hidden,
        heads,
        inner: needed(config, "encoder_ffn_dim", MOST_CHANNELS)?,
        layers: needed(config, "decoder_layers", MOST_LAYOUT_REPEATS)?,
        decoder_inner: needed(config, "decoder_ffn_dim", MOST_CHANNELS)?,
        points: needed(config, "decoder_n_points", MOST_LAYOUT_REPEATS)?,
        queries: needed(config, "num_queries", MOST_QUERIES)?,
        pointer: needed(config, "global_pointer_head_size", MOST_CHANNELS)?,
        fusion_steps: needed(config, "s2r_steps", MOST_LAYOUT_REPEATS)?,
        damping: small(config, "s2r_damping")?,
        warp_bins: needed(config, "deform_kbins", MOST_CHANNELS)?,
        labels: labels(config)?,
    })
}

fn side(stated: &Value) -> Result<usize, Unfit> {
    let size =
        stated.get("size").filter(|value| value.is_object()).ok_or_else(|| pictured(String::from("lacks `size`")))?;
    let one = |key: &str| size.get(key).and_then(Value::as_u64).filter(|side| (1..=MOST_LAYOUT_SIDE).contains(side));
    let (Some(height), Some(width)) = (one("height"), one("width")) else {
        return Err(pictured(format!("has a `size` without a height and a width up to {MOST_LAYOUT_SIDE}")));
    };
    let scale = stated.get("rescale_factor").and_then(Value::as_f64).unwrap_or(0.0);
    let plain = |key: &str, wanted: f64| {
        let near = |value: &Value| value.as_f64().is_some_and(|found| (found - wanted).abs() < 1.0e-9);
        stated.get(key).and_then(Value::as_array).is_some_and(|all| all.iter().all(near))
    };
    let bicubic = stated.get("resample").and_then(Value::as_u64) == Some(BICUBIC);
    let scaled = scale.mul_add(PIXEL_SCALE, -1.0).abs() < 1.0e-6;
    if height != width || !bicubic || !scaled || !plain("image_mean", 0.0) || !plain("image_std", 1.0) {
        let wanted = "a square size, bicubic resampling, pixels divided by 255, a mean of 0 and a spread of 1";
        return Err(pictured(format!("prepares a picture otherwise than the graph does: sift writes {wanted}")));
    }
    Ok(far(height))
}

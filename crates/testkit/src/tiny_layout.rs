use std::collections::BTreeMap;
use std::error::Error;
use std::fs;
use std::path::Path;

use crate::seeded::Seeded;
use crate::tiny::{Made, Maker, save};

pub const PLAN_SIDE: usize = 64;
pub const PLAN_STEM: [usize; 3] = [3, 4, 6];
pub const PLAN_STRIDES: [usize; 3] = [8, 16, 32];
pub const PLAN_HIDDEN: usize = 8;
pub const PLAN_HEADS: usize = 2;
pub const PLAN_INNER: usize = 16;
pub const PLAN_LAYERS: usize = 2;
pub const PLAN_POINTS: usize = 2;
pub const PLAN_QUERIES: usize = 6;
pub const PLAN_CLASSES: usize = 3;
pub const PLAN_POINTER: usize = 8;
pub const PLAN_FUSION_STEPS: usize = 3;
pub const PLAN_DAMPING: f32 = 0.5;
pub const PLAN_WARP_WIDTH: usize = 8;
pub const PLAN_WARP_BINS: usize = 5;
pub const PLAN_BOX_NUMBERS: usize = 10;
pub const PLAN_CSP_REPEATS: usize = 3;
const PLAN_SEED: u64 = 23;
const PLAN_NORM_PARTS: [&str; 4] = ["weight", "bias", "running_mean", "running_var"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TinyStage {
    pub input: usize,
    pub middle: usize,
    pub output: usize,
    pub blocks: usize,
    pub layers: usize,
    pub kernel: usize,
    pub downsample: bool,
    pub light: bool,
}

pub const PLAN_STAGES: [TinyStage; 4] = [
    TinyStage { input: 6, middle: 4, output: 8, blocks: 1, layers: 2, kernel: 3, downsample: false, light: false },
    TinyStage { input: 8, middle: 6, output: 16, blocks: 1, layers: 2, kernel: 3, downsample: true, light: false },
    TinyStage { input: 16, middle: 8, output: 24, blocks: 2, layers: 2, kernel: 5, downsample: true, light: true },
    TinyStage { input: 24, middle: 12, output: 32, blocks: 1, layers: 2, kernel: 5, downsample: true, light: true },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellScores {
    Varied,
    Alike,
}

pub struct TinyLayout {
    side: usize,
    held: BTreeMap<String, Vec<f32>>,
}

impl TinyLayout {
    #[must_use]
    pub const fn side(&self) -> usize {
        self.side
    }

    #[must_use]
    pub fn weight(&self, name: &str) -> &[f32] {
        self.held.get(&format!("model.{name}")).map_or(&[], Vec::as_slice)
    }
}

fn listed<T: ToString>(values: impl IntoIterator<Item = T>) -> String {
    values.into_iter().map(|value| value.to_string()).collect::<Vec<String>>().join(", ")
}

#[must_use]
pub fn layout_config() -> String {
    let stage = |pick: fn(&TinyStage) -> String| listed(PLAN_STAGES.iter().map(pick));
    let backbone = format!(
        "{{\"model_type\": \"hgnet_v2\", \"hidden_act\": \"relu\", \"stem_channels\": [{}], \
         \"stage_in_channels\": [{}], \"stage_mid_channels\": [{}], \"stage_out_channels\": [{}], \
         \"stage_num_blocks\": [{}], \"stage_numb_of_layers\": [{}], \"stage_kernel_size\": [{}], \
         \"stage_downsample\": [{}], \"stage_light_block\": [{}]}}",
        listed(PLAN_STEM),
        stage(|one| one.input.to_string()),
        stage(|one| one.middle.to_string()),
        stage(|one| one.output.to_string()),
        stage(|one| one.blocks.to_string()),
        stage(|one| one.layers.to_string()),
        stage(|one| one.kernel.to_string()),
        stage(|one| one.downsample.to_string()),
        stage(|one| one.light.to_string()),
    );
    let labels = listed((0..PLAN_CLASSES).map(|class| format!("\"{class}\": \"kind{class}\"")));
    format!(
        "{{\"model_type\": \"pp_doclayout_v4\", \"activation_function\": \"silu\", \
         \"encoder_activation_function\": \"gelu\", \"decoder_activation_function\": \"relu\", \
         \"encoder_layers\": 1, \"num_feature_levels\": 3, \"num_coords\": {PLAN_BOX_NUMBERS}, \"deform_level\": 1, \
         \"positional_encoding_temperature\": 10000, \"layer_norm_eps\": 1e-05, \"batch_norm_eps\": 1e-05, \
         \"backbone_config\": {backbone}, \"decoder_attention_heads\": {PLAN_HEADS}, \
         \"encoder_attention_heads\": {PLAN_HEADS}, \"hidden_size\": {PLAN_HIDDEN}, \
         \"encoder_hidden_dim\": {PLAN_HIDDEN}, \"feat_strides\": [{}], \"encoder_ffn_dim\": {PLAN_INNER}, \
         \"decoder_layers\": {PLAN_LAYERS}, \"decoder_ffn_dim\": {PLAN_INNER}, \"decoder_n_points\": {PLAN_POINTS}, \
         \"num_queries\": {PLAN_QUERIES}, \"global_pointer_head_size\": {PLAN_POINTER}, \
         \"s2r_steps\": {PLAN_FUSION_STEPS}, \"s2r_damping\": {PLAN_DAMPING}, \"deform_kbins\": {PLAN_WARP_BINS}, \
         \"id2label\": {{{labels}}}}}",
        listed(PLAN_STRIDES),
    )
}

#[must_use]
pub fn layout_picturing(side: usize) -> String {
    format!(
        "{{\"do_resize\": true, \"size\": {{\"height\": {side}, \"width\": {side}}}, \"resample\": 3, \
         \"rescale_factor\": 0.00392156862745098, \"image_mean\": [0, 0, 0], \"image_std\": [1, 1, 1]}}"
    )
}

fn norm(maker: &mut Maker, part: &str, width: usize) -> Made {
    for piece in PLAN_NORM_PARTS {
        let (around, spread) = if piece == "running_var" || piece == "weight" { (1.0, 0.3) } else { (0.0, 0.2) };
        maker.put(&format!("model.{part}.{piece}"), &[width], around, spread)?;
    }
    Ok(())
}

struct Kernel {
    output: usize,
    input: usize,
    side: usize,
}

fn conv(maker: &mut Maker, names: [&str; 2], kernel: &Kernel) -> Made {
    let [weight, normed] = names;
    maker.put(&format!("model.{weight}"), &[kernel.output, kernel.input, kernel.side, kernel.side], 0.0, 0.3)?;
    norm(maker, normed, kernel.output)
}

fn unit(maker: &mut Maker, key: &str, kernel: &Kernel) -> Made {
    conv(maker, [&format!("{key}.convolution.weight"), &format!("{key}.normalization")], kernel)
}

fn fused(maker: &mut Maker, key: &str, kernel: &Kernel) -> Made {
    conv(maker, [&format!("{key}.conv.weight"), &format!("{key}.norm")], kernel)
}

fn linear(maker: &mut Maker, part: &str, rows: usize, columns: usize) -> Made {
    maker.matrix(&format!("model.{part}.weight"), rows, columns)?;
    maker.bias(&format!("model.{part}.bias"), rows)
}

fn layer_norm(maker: &mut Maker, part: &str) -> Made {
    maker.scale(&format!("model.{part}.weight"), PLAN_HIDDEN)?;
    maker.bias(&format!("model.{part}.bias"), PLAN_HIDDEN)
}

fn backbone(maker: &mut Maker) -> Made {
    let [colours, first, second] = PLAN_STEM;
    let stem = |name: &str| format!("backbone.model.embedder.{name}");
    unit(maker, &stem("stem1"), &Kernel { output: first, input: colours, side: 3 })?;
    unit(maker, &stem("stem2a"), &Kernel { output: first.div_euclid(2), input: first, side: 2 })?;
    unit(maker, &stem("stem2b"), &Kernel { output: first, input: first.div_euclid(2), side: 2 })?;
    unit(maker, &stem("stem3"), &Kernel { output: first, input: first.saturating_mul(2), side: 3 })?;
    unit(maker, &stem("stem4"), &Kernel { output: second, input: first, side: 1 })?;
    for (number, stage) in PLAN_STAGES.iter().enumerate() {
        let key = format!("backbone.model.encoder.stages.{number}");
        if stage.downsample {
            unit(maker, &format!("{key}.downsample"), &Kernel { output: stage.input, input: 1, side: 3 })?;
        }
        for block in 0..stage.blocks {
            let given = if block == 0 { stage.input } else { stage.output };
            stage_block(maker, &format!("{key}.blocks.{block}"), stage, given)?;
        }
    }
    Ok(())
}

fn stage_block(maker: &mut Maker, key: &str, stage: &TinyStage, given: usize) -> Made {
    for layer in 0..stage.layers {
        let input = if layer == 0 { given } else { stage.middle };
        let part = format!("{key}.layers.{layer}");
        if stage.light {
            unit(maker, &format!("{part}.conv1"), &Kernel { output: stage.middle, input, side: 1 })?;
            unit(maker, &format!("{part}.conv2"), &Kernel { output: stage.middle, input: 1, side: stage.kernel })?;
        } else {
            unit(maker, &part, &Kernel { output: stage.middle, input, side: stage.kernel })?;
        }
    }
    let gathered = given.saturating_add(stage.layers.saturating_mul(stage.middle));
    let half = stage.output.div_euclid(2);
    unit(maker, &format!("{key}.aggregation.0"), &Kernel { output: half, input: gathered, side: 1 })?;
    unit(maker, &format!("{key}.aggregation.1"), &Kernel { output: stage.output, input: half, side: 1 })
}

fn attention(maker: &mut Maker, part: &str) -> Made {
    for projection in ["q_proj", "k_proj", "v_proj", "out_proj"] {
        linear(maker, &format!("{part}.{projection}"), PLAN_HIDDEN, PLAN_HIDDEN)?;
    }
    Ok(())
}

fn pyramid(maker: &mut Maker) -> Made {
    let wide = PLAN_HIDDEN;
    for (level, stage) in PLAN_STAGES.iter().skip(1).enumerate() {
        for part in ["encoder_input_proj", "decoder_input_proj"] {
            let input = if part == "encoder_input_proj" { stage.output } else { wide };
            let [weight, normed] = [format!("{part}.{level}.0.weight"), format!("{part}.{level}.1")];
            conv(maker, [&weight, &normed], &Kernel { output: wide, input, side: 1 })?;
        }
    }
    let layer = "encoder.encoder.0.layers.0";
    attention(maker, &format!("{layer}.self_attn"))?;
    layer_norm(maker, &format!("{layer}.self_attn_layer_norm"))?;
    linear(maker, &format!("{layer}.fc1"), PLAN_INNER, wide)?;
    linear(maker, &format!("{layer}.fc2"), wide, PLAN_INNER)?;
    layer_norm(maker, &format!("{layer}.final_layer_norm"))?;
    for number in 0..PLAN_STRIDES.len().saturating_sub(1) {
        fused(maker, &format!("encoder.lateral_convs.{number}"), &Kernel { output: wide, input: wide, side: 1 })?;
        fused(maker, &format!("encoder.downsample_convs.{number}"), &Kernel { output: wide, input: wide, side: 3 })?;
        for blocks in ["fpn_blocks", "pan_blocks"] {
            let key = format!("encoder.{blocks}.{number}");
            let both = Kernel { output: wide, input: wide.saturating_mul(2), side: 1 };
            fused(maker, &format!("{key}.conv1"), &both)?;
            fused(maker, &format!("{key}.conv2"), &both)?;
            for repeat in 0..PLAN_CSP_REPEATS {
                let part = format!("{key}.bottlenecks.{repeat}");
                fused(maker, &format!("{part}.conv1"), &Kernel { output: wide, input: wide, side: 3 })?;
                fused(maker, &format!("{part}.conv2"), &Kernel { output: wide, input: wide, side: 1 })?;
            }
        }
    }
    Ok(())
}

fn box_head(maker: &mut Maker, part: &str) -> Made {
    linear(maker, &format!("{part}.layers.0"), PLAN_HIDDEN, PLAN_HIDDEN)?;
    linear(maker, &format!("{part}.layers.1"), PLAN_HIDDEN, PLAN_HIDDEN)?;
    linear(maker, &format!("{part}.layers.2"), PLAN_BOX_NUMBERS, PLAN_HIDDEN)
}

fn decoder(maker: &mut Maker) -> Made {
    let wide = PLAN_HIDDEN;
    linear(maker, "enc_output.0", wide, wide)?;
    layer_norm(maker, "enc_output.1")?;
    linear(maker, "enc_score_head", PLAN_CLASSES, wide)?;
    box_head(maker, "enc_bbox_head")?;
    linear(maker, "decoder.query_pos_head.layers.0", wide.saturating_mul(2), PLAN_BOX_NUMBERS)?;
    linear(maker, "decoder.query_pos_head.layers.1", wide, wide.saturating_mul(2))?;
    let spread = PLAN_HEADS.saturating_mul(PLAN_STRIDES.len()).saturating_mul(PLAN_POINTS);
    for number in 0..PLAN_LAYERS {
        let key = format!("decoder.layers.{number}");
        attention(maker, &format!("{key}.self_attn"))?;
        linear(maker, &format!("{key}.encoder_attn.sampling_offsets"), spread.saturating_mul(2), wide)?;
        linear(maker, &format!("{key}.encoder_attn.attention_weights"), spread, wide)?;
        linear(maker, &format!("{key}.encoder_attn.value_proj"), wide, wide)?;
        linear(maker, &format!("{key}.encoder_attn.output_proj"), wide, wide)?;
        for normed in ["self_attn_layer_norm", "encoder_attn_layer_norm", "final_layer_norm"] {
            layer_norm(maker, &format!("{key}.{normed}"))?;
        }
        linear(maker, &format!("{key}.fc1"), PLAN_INNER, wide)?;
        linear(maker, &format!("{key}.fc2"), wide, PLAN_INNER)?;
        box_head(maker, &format!("decoder.bbox_embed.{number}"))?;
        linear(maker, &format!("decoder.class_embed.{number}"), PLAN_CLASSES, wide)?;
        linear(maker, &format!("decoder_order_head.{number}"), wide, wide)?;
        linear(maker, &format!("decoder_roor_order_head.{number}"), wide, wide)?;
    }
    for pointer in ["decoder_global_pointer", "decoder_roor_global_pointer"] {
        linear(maker, &format!("{pointer}.q_proj"), PLAN_POINTER, wide)?;
        linear(maker, &format!("{pointer}.k_proj"), PLAN_POINTER, wide)?;
    }
    maker.put("model.s2r_fusion.a", &[1], 0.6, 0.0)?;
    maker.matrix("model.denoising_class_embed.weight", PLAN_CLASSES, wide)
}

fn warp(maker: &mut Maker) -> Made {
    let (wide, kept) = (PLAN_WARP_WIDTH, PLAN_HIDDEN.saturating_add(2));
    let numbers = PLAN_WARP_BINS.saturating_mul(2).saturating_add(7);
    let sides = [[wide, kept, 3, 3], [wide, wide, 3, 3], [wide, wide, 3, 3], [numbers, wide, 1, 1]];
    for (place, shape) in sides.iter().enumerate() {
        let key = format!("model.deform_head.body.{}", place.saturating_mul(2));
        maker.put(&format!("{key}.weight"), shape, 0.0, 0.3)?;
        maker.bias(&format!("{key}.bias"), shape.first().copied().unwrap_or(0))?;
    }
    maker.put("model.deform_head.bin_centers", &[PLAN_WARP_BINS], 0.0, 1.5)
}

pub fn published_layout(folder: &Path, side: usize, scores: CellScores) -> Result<TinyLayout, Box<dyn Error>> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join("config.json"), layout_config())?;
    fs::write(folder.join("preprocessor_config.json"), layout_picturing(side))?;
    let mut maker = Maker { seeded: Seeded::new(PLAN_SEED), held: BTreeMap::new() };
    backbone(&mut maker)?;
    pyramid(&mut maker)?;
    decoder(&mut maker)?;
    warp(&mut maker)?;
    if scores == CellScores::Alike {
        maker.put("model.enc_score_head.weight", &[PLAN_CLASSES, PLAN_HIDDEN], 0.0, 0.0)?;
    }
    save(&folder.join("model.safetensors"), &maker.held)?;
    let held = maker.held.into_iter().map(|(name, weight)| (name, weight.values)).collect();
    Ok(TinyLayout { side, held })
}

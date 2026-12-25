use crate::laid::maps::{FeatureMap, MapKernel, MapNorm, squared};
use crate::laid::rows::{Dense, TokenRows, real};
use crate::sighted::gelu_erf;
use crate::tiny_layout::{PLAN_CSP_REPEATS, PLAN_HEADS, PLAN_HIDDEN, PLAN_STAGES, PLAN_STRIDES, TinyLayout, TinyStage};

const PLACE_BASE: f32 = 10_000.0;

pub(crate) const fn relu(value: f32) -> f32 {
    value.max(0.0)
}

fn silu(value: f32) -> f32 {
    value / (1.0 + (-value).exp())
}

pub(crate) struct KernelShape {
    pub(crate) side: usize,
    pub(crate) stride: usize,
    pub(crate) groups: usize,
}

impl KernelShape {
    pub(crate) const fn plain(side: usize) -> Self {
        Self { side, stride: 1, groups: 1 }
    }
}

pub(crate) fn dense<'a>(model: &'a TinyLayout, part: &str) -> Dense<'a> {
    Dense { weight: model.weight(&format!("{part}.weight")), bias: model.weight(&format!("{part}.bias")) }
}

fn normed(model: &TinyLayout, map: &FeatureMap, names: [&str; 2], shaped: &KernelShape) -> FeatureMap {
    let [kernel, norm] = names;
    let piece = |name: &str| model.weight(&format!("{norm}.{name}"));
    let outputs = piece("weight").len();
    let how = MapKernel {
        weight: model.weight(kernel),
        bias: &[],
        outputs,
        side: shaped.side,
        stride: shaped.stride,
        groups: shaped.groups,
        dilation: 1,
    };
    let frozen = MapNorm {
        weight: piece("weight"),
        bias: piece("bias"),
        mean: piece("running_mean"),
        spread: piece("running_var"),
    };
    map.convolved(&how).normed(&frozen)
}

fn unit(model: &TinyLayout, map: &FeatureMap, key: &str, shaped: &KernelShape) -> FeatureMap {
    normed(model, map, [&format!("{key}.convolution.weight"), &format!("{key}.normalization")], shaped)
}

fn fused(model: &TinyLayout, map: &FeatureMap, key: &str, shaped: &KernelShape) -> FeatureMap {
    normed(model, map, [&format!("{key}.conv.weight"), &format!("{key}.norm")], shaped)
}

fn stem(model: &TinyLayout, picture: &FeatureMap) -> FeatureMap {
    let key = |name: &str| format!("backbone.model.embedder.{name}");
    let first = unit(model, picture, &key("stem1"), &KernelShape { side: 3, stride: 2, groups: 1 }).fired(relu);
    let wide = first.edge_padded();
    let narrow = unit(model, &wide, &key("stem2a"), &KernelShape::plain(2)).fired(relu).edge_padded();
    let narrow = unit(model, &narrow, &key("stem2b"), &KernelShape::plain(2)).fired(relu);
    let both = wide.pooled().beside(&narrow);
    let third = unit(model, &both, &key("stem3"), &KernelShape { side: 3, stride: 2, groups: 1 }).fired(relu);
    unit(model, &third, &key("stem4"), &KernelShape::plain(1)).fired(relu)
}

fn block(model: &TinyLayout, input: &FeatureMap, key: &str, stage: &TinyStage) -> FeatureMap {
    let mut gathered = input.clone();
    let mut last = input.clone();
    for layer in 0..stage.layers {
        let part = format!("{key}.layers.{layer}");
        last = if stage.light {
            let thin = unit(model, &last, &format!("{part}.conv1"), &KernelShape::plain(1));
            let each = KernelShape { side: stage.kernel, stride: 1, groups: stage.middle };
            unit(model, &thin, &format!("{part}.conv2"), &each).fired(relu)
        } else {
            unit(model, &last, &part, &KernelShape::plain(stage.kernel)).fired(relu)
        };
        gathered = gathered.beside(&last);
    }
    let half = unit(model, &gathered, &format!("{key}.aggregation.0"), &KernelShape::plain(1)).fired(relu);
    unit(model, &half, &format!("{key}.aggregation.1"), &KernelShape::plain(1)).fired(relu)
}

fn backbone(model: &TinyLayout, picture: &FeatureMap) -> Vec<FeatureMap> {
    let mut held = stem(model, picture);
    let mut levels = Vec::new();
    for (number, stage) in PLAN_STAGES.iter().enumerate() {
        let key = format!("backbone.model.encoder.stages.{number}");
        if stage.downsample {
            held = unit(
                model,
                &held,
                &format!("{key}.downsample"),
                &KernelShape { side: 3, stride: 2, groups: stage.input },
            );
        }
        for place in 0..stage.blocks {
            let made = block(model, &held, &format!("{key}.blocks.{place}"), stage);
            held = if place > 0 { made.plus(&held) } else { made };
        }
        levels.push(held.clone());
    }
    levels.into_iter().skip(PLAN_STAGES.len().saturating_sub(PLAN_STRIDES.len())).collect()
}

pub(crate) fn projected(model: &TinyLayout, levels: &[FeatureMap], part: &str) -> Vec<FeatureMap> {
    let one = |(number, level): (usize, &FeatureMap)| {
        normed(
            model,
            level,
            [&format!("{part}.{number}.0.weight"), &format!("{part}.{number}.1")],
            &KernelShape::plain(1),
        )
    };
    levels.iter().enumerate().map(one).collect()
}

fn place_table(side: usize) -> TokenRows {
    let quarter = PLAN_HIDDEN.div_euclid(4);
    let rate = |turn: usize| PLACE_BASE.powf(-real(turn) / real(quarter.max(1)));
    let waves = |place: usize| {
        let sines = (0..quarter).map(move |turn| (real(place) * rate(turn)).sin());
        sines.chain((0..quarter).map(move |turn| (real(place) * rate(turn)).cos()))
    };
    let cells = (0..side).flat_map(|row| (0..side).map(move |column| (row, column)));
    TokenRows { width: PLAN_HIDDEN, values: cells.flat_map(|(row, column)| waves(row).chain(waves(column))).collect() }
}

pub(crate) fn self_attended(model: &TinyLayout, given: [&TokenRows; 2], key: &str) -> TokenRows {
    let [input, placed] = given;
    let asking = placed.linear(&dense(model, &format!("{key}.q_proj")));
    let keys = placed.linear(&dense(model, &format!("{key}.k_proj")));
    let values = input.linear(&dense(model, &format!("{key}.v_proj")));
    asking.attended(&keys, &values, PLAN_HEADS).linear(&dense(model, &format!("{key}.out_proj")))
}

fn attended(model: &TinyLayout, level: &FeatureMap) -> FeatureMap {
    let key = "encoder.encoder.0.layers.0";
    let tokens = level.lined();
    let placed = tokens.plus(&place_table(level.side));
    let mixed = self_attended(model, [&tokens, &placed], &format!("{key}.self_attn"));
    let first = tokens.plus(&mixed).evened(&dense(model, &format!("{key}.self_attn_layer_norm")));
    let fed = first.linear(&dense(model, &format!("{key}.fc1"))).fired(gelu_erf);
    let fed = fed.linear(&dense(model, &format!("{key}.fc2")));
    let second = first.plus(&fed).evened(&dense(model, &format!("{key}.final_layer_norm")));
    squared(&second, 0, level.side)
}

fn csp(model: &TinyLayout, input: &FeatureMap, key: &str) -> FeatureMap {
    let mut held = fused(model, input, &format!("{key}.conv1"), &KernelShape::plain(1)).fired(silu);
    for number in 0..PLAN_CSP_REPEATS {
        let part = format!("{key}.bottlenecks.{number}");
        let wide = fused(model, &held, &format!("{part}.conv1"), &KernelShape::plain(3));
        let thin = fused(model, &held, &format!("{part}.conv2"), &KernelShape::plain(1));
        held = wide.plus(&thin).fired(silu);
    }
    held.plus(&fused(model, input, &format!("{key}.conv2"), &KernelShape::plain(1)).fired(silu))
}

pub(crate) fn pyramid(model: &TinyLayout, picture: &FeatureMap) -> Vec<FeatureMap> {
    let levels = projected(model, &backbone(model, picture), "encoder_input_proj");
    let Some((last, shallower)) = levels.split_last() else { return Vec::new() };
    let mut top = attended(model, last);
    let mut laterals = Vec::with_capacity(shallower.len());
    for (number, level) in shallower.iter().rev().enumerate() {
        let lateral =
            fused(model, &top, &format!("encoder.lateral_convs.{number}"), &KernelShape::plain(1)).fired(silu);
        top = csp(model, &lateral.doubled().beside(level), &format!("encoder.fpn_blocks.{number}"));
        laterals.push(lateral);
    }
    let mut outs = vec![top.clone()];
    for (number, lateral) in laterals.iter().rev().enumerate() {
        let key = format!("encoder.downsample_convs.{number}");
        let lowered = fused(model, &top, &key, &KernelShape { side: 3, stride: 2, groups: 1 }).fired(silu);
        top = csp(model, &lowered.beside(lateral), &format!("encoder.pan_blocks.{number}"));
        outs.push(top.clone());
    }
    outs
}

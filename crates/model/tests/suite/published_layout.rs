use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published_layout::{LayoutShape, PublishedLayout, StageShape};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::tiny_layout::{
    PLAN_DAMPING, PLAN_FUSION_STEPS, PLAN_HEADS, PLAN_HIDDEN, PLAN_INNER, PLAN_LAYERS, PLAN_POINTER, PLAN_POINTS,
    PLAN_QUERIES, PLAN_SIDE, PLAN_STAGES, PLAN_STEM, PLAN_STRIDES, PLAN_WARP_BINS, layout_config, layout_picturing,
};

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Placed {
    memory: Memory,
    deadline: Deadline,
}

fn placed(config: &str, picturing: &str) -> Result<Placed, Unfit> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let memory = Memory::from(Arc::clone(&clock));
    memory.write(Path::new("model/config.json"), config.as_bytes())?;
    memory.write(Path::new("model/preprocessor_config.json"), picturing.as_bytes())?;
    Ok(Placed { memory, deadline: Deadline::within(clock.as_ref(), Duration::from_secs(60)) })
}

fn opened(config: &str, picturing: &str) -> Result<PublishedLayout, Unfit> {
    let placed = placed(config, picturing)?;
    PublishedLayout::open(&placed.memory, Path::new("model"), placed.deadline)
}

fn refused(from: &str, to: &str) -> String {
    let config = layout_config();
    let changed = config.replacen(from, to, 1);
    if changed == config {
        return format!("the settings lack {from}");
    }
    opened(&changed, &layout_picturing(PLAN_SIDE)).err().map_or_else(String::new, |unfit| unfit.to_string())
}

fn pictured(from: &str, to: &str) -> String {
    let picturing = layout_picturing(PLAN_SIDE);
    let changed = picturing.replacen(from, to, 1);
    if changed == picturing {
        return format!("the settings lack {from}");
    }
    opened(&layout_config(), &changed).err().map_or_else(String::new, |unfit| unfit.to_string())
}

#[test]
fn a_published_layout_model_gives_its_shape_and_where_its_weights_lie() -> Tested {
    let layout = opened(&layout_config(), &layout_picturing(PLAN_SIDE))?;
    let stage = |one: &sift_testkit::tiny_layout::TinyStage| StageShape {
        input: one.input,
        middle: one.middle,
        output: one.output,
        blocks: one.blocks,
        layers: one.layers,
        kernel: one.kernel,
        downsample: one.downsample,
        light: one.light,
    };
    let wanted = LayoutShape {
        side: PLAN_SIDE,
        stem: PLAN_STEM.to_vec(),
        stages: PLAN_STAGES.iter().map(stage).collect(),
        strides: PLAN_STRIDES.to_vec(),
        hidden: PLAN_HIDDEN,
        heads: PLAN_HEADS,
        inner: PLAN_INNER,
        layers: PLAN_LAYERS,
        decoder_inner: PLAN_INNER,
        points: PLAN_POINTS,
        queries: PLAN_QUERIES,
        pointer: PLAN_POINTER,
        fusion_steps: PLAN_FUSION_STEPS,
        damping: PLAN_DAMPING,
        warp_bins: PLAN_WARP_BINS,
        labels: vec!["kind0".to_owned(), "kind1".to_owned(), "kind2".to_owned()],
    };
    assert_eq!(layout.shape, wanted);
    assert_eq!(layout.weights(), Path::new("model").join("model.safetensors"));
    Ok(())
}

#[test]
fn a_folder_is_a_layout_model_by_the_kind_its_settings_name() -> Tested {
    let own = placed(&layout_config(), &layout_picturing(PLAN_SIDE))?;
    assert!(PublishedLayout::is_one(&own.memory, Path::new("model"), own.deadline)?);
    let other = placed(&layout_config().replace("pp_doclayout_v4", "rt_detr"), "{}")?;
    assert!(!PublishedLayout::is_one(&other.memory, Path::new("model"), other.deadline)?);
    let broken = placed("{", "{}")?;
    let said = PublishedLayout::is_one(&broken.memory, Path::new("model"), broken.deadline).err();
    let said = said.map_or_else(String::new, |unfit| unfit.to_string());
    assert!(said.starts_with("the model's config.json is not JSON"), "{said}");
    Ok(())
}

#[test]
fn a_layout_model_built_otherwise_than_sift_writes_it_is_refused_with_what_differs() {
    let cases = [
        ("\"pp_doclayout_v4\"", "\"rt_detr\"", "is of the kind `rt_detr`, where a layout model that sift packs is"),
        ("\"activation_function\": \"silu\"", "\"activation_function\": \"relu\"", "has a `activation_function` of"),
        ("\"encoder_layers\": 1", "\"encoder_layers\": 2", "has a `encoder_layers` of 2, where sift writes 1 alone"),
        ("\"num_coords\": 10", "\"num_coords\": 4", "has a `num_coords` of 4, where sift writes 10 alone"),
        ("\"layer_norm_eps\": 1e-05", "\"layer_norm_eps\": 1e-06", "has a `layer_norm_eps` of 0.000001, where"),
        ("\"batch_norm_eps\": 1e-05", "\"batch_norm_eps\": 0.001", "has a `batch_norm_eps` of 0.001, where sift"),
        ("\"hidden_act\": \"relu\"", "\"hidden_act\": \"gelu\"", "has a `hidden_act` of"),
        ("\"encoder_attention_heads\": 2", "\"encoder_attention_heads\": 4", "has a `encoder_attention_heads` of 4"),
        ("\"encoder_hidden_dim\": 8", "\"encoder_hidden_dim\": 16", "has a `encoder_hidden_dim` of 16, where"),
        ("\"stem_channels\": [3, 4, 6]", "\"stem_channels\": [3, 4]", "has a `stem_channels` that is not a list of 3"),
        (
            "\"stage_downsample\": [false,",
            "\"stage_downsample\": [0,",
            "has a `stage_downsample` that is not a list of",
        ),
        ("\"num_queries\": 6", "\"num_queries\": 5000", "has a `num_queries` of 5000, where 1 to 4096 can be run"),
        ("\"s2r_damping\": 0.5", "\"s2r_damping\": \"half\"", "has a `s2r_damping` that is not a number a model"),
        ("\"backbone_config\": {", "\"backbone\": {", "lacks `backbone_config`"),
        ("\"id2label\": {", "\"labels\": {", "lacks `id2label`, the names of what it finds"),
        ("\"0\": \"kind0\"", "\"7\": \"kind0\"", "has an `id2label` that does not name its classes from 0 on"),
    ];
    for (from, to, what) in cases {
        let said = refused(from, to);
        assert!(said.starts_with("the model's config.json ") && said.contains(what), "{from}: {said}");
    }
    let broken = opened("{", &layout_picturing(PLAN_SIDE)).err().map_or_else(String::new, |unfit| unfit.to_string());
    assert!(broken.starts_with("the model's config.json is not JSON"), "{broken}");
}

#[test]
fn a_layout_model_whose_pictures_are_prepared_otherwise_than_the_graph_does_is_refused() {
    let otherwise = "prepares a picture otherwise than the graph does: sift writes a square size, bicubic resampling, \
                     pixels divided by 255, a mean of 0 and a spread of 1";
    let cases = [
        ("\"size\":", "\"sizes\":", "lacks `size`"),
        ("\"height\": 64", "\"height\": 0", "has a `size` without a height and a width up to 4096"),
        ("\"width\": 64", "\"width\": 5000", "has a `size` without a height and a width up to 4096"),
        ("\"width\": 64", "\"width\": 32", otherwise),
        ("\"resample\": 3", "\"resample\": 2", otherwise),
        ("0.00392156862745098", "0.5", otherwise),
        ("\"image_mean\": [0, 0, 0]", "\"image_mean\": [0.5, 0, 0]", otherwise),
        ("\"image_std\": [1, 1, 1]", "\"image_std\": [1, 1, 0.5]", otherwise),
        ("\"image_std\": [1, 1, 1]", "\"image_std\": 1", otherwise),
    ];
    for (from, to, what) in cases {
        let said = pictured(from, to);
        assert!(said.starts_with("the model's preprocessor_config.json ") && said.contains(what), "{from}: {said}");
    }
    let broken = opened(&layout_config(), "{").err().map_or_else(String::new, |unfit| unfit.to_string());
    assert!(broken.starts_with("the model's preprocessor_config.json is not JSON"), "{broken}");
}

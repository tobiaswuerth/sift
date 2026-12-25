use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published_reader::{PublishedReader, ReaderShape, SightShape};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

const READER: &str = "\"model_type\": \"paddleocr_vl\", \"hidden_size\": 1024, \"num_hidden_layers\": 18, \
    \"num_attention_heads\": 16, \"num_key_value_heads\": 2, \"head_dim\": 128, \"intermediate_size\": 3072, \
    \"rms_norm_eps\": 1e-05, \"rope_theta\": 500000, \"use_3d_rope\": true, \"hidden_act\": \"silu\", \
    \"use_bias\": false, \"vision_config\": {\"hidden_size\": 1152, \"num_hidden_layers\": 27, \
    \"num_attention_heads\": 16, \"patch_size\": 14, \"image_size\": 384, \"spatial_merge_size\": 2, \
    \"layer_norm_eps\": 1e-06, \"hidden_act\": \"gelu_pytorch_tanh\"}";

const PICTURING: &str = "{\"min_pixels\": 112896, \"max_pixels\": 1003520, \"image_mean\": [0.5, 0.5, 0.5], \
    \"image_std\": [0.5, 0.5, 0.5], \"patch_size\": 14, \"merge_size\": 2}";

fn opened(config: &str) -> Result<PublishedReader, Unfit> {
    opened_with(config, PICTURING)
}

fn opened_with(config: &str, picturing: &str) -> Result<PublishedReader, Unfit> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let memory = Memory::from(Arc::clone(&clock));
    memory.write(Path::new("model/config.json"), format!("{{{config}}}").as_bytes())?;
    memory.write(Path::new("model/preprocessor_config.json"), picturing.as_bytes())?;
    memory.write(Path::new("model/tokenizer.json"), b"{}")?;
    PublishedReader::open(&memory, Path::new("model"), Deadline::within(clock.as_ref(), Duration::from_secs(60)))
}

fn refused(config: &str) -> String {
    opened(config).err().map_or_else(String::new, |unfit| unfit.to_string())
}

#[test]
fn a_published_reader_gives_the_shape_of_its_decoder_and_where_its_weights_lie() -> Tested {
    let reader = opened(READER)?;
    let sight = SightShape {
        layers: 27,
        hidden: 1152,
        heads: 16,
        patch: 14,
        side: 27,
        merge: 2,
        eps: 1.0e-6,
        theta: 10_000.0,
        least_pixels: 112_896,
        most_pixels: 1_003_520,
    };
    let wanted = ReaderShape {
        layers: 18,
        hidden: 1024,
        heads: 16,
        kv_heads: 2,
        head_dim: 128,
        eps: 1.0e-5,
        theta: 500_000.0,
        sight,
    };
    assert_eq!(reader.shape, wanted);
    assert_eq!(reader.shape.decoder().sections(), [16, 24, 24]);
    assert_eq!(reader.weights(), Path::new("model").join("model.safetensors"));
    assert_eq!(reader.tokenizer, b"{}");
    let small = ReaderShape { head_dim: 16, ..wanted };
    assert_eq!(small.decoder().sections(), [2, 3, 3]);
    Ok(())
}

#[test]
fn a_model_that_is_no_reader_sift_writes_is_refused_with_what_is_wrong() {
    let advice = ": name a folder holding a whole model";
    let cases = [
        (
            READER.replace("paddleocr_vl", "qwen3"),
            "is of the kind `qwen3`, where a reading model that sift packs is of the kind `paddleocr_vl`",
        ),
        (
            READER.replace("\"head_dim\": 128", "\"head_dim\": 24"),
            "has a `head_dim` of 24, where a multiple of 16 is needed to place a token by its three numbers",
        ),
        (
            READER.replace("\"use_3d_rope\": true", "\"use_3d_rope\": false"),
            "does not set `use_3d_rope`, by which the tokens of a picture are placed",
        ),
        (
            READER.replace("\"use_bias\": false", "\"use_bias\": true"),
            "sets `use_bias`, where sift writes a model without such biases alone",
        ),
        (
            READER.replace("\"num_key_value_heads\": 2", "\"num_key_value_heads\": 3"),
            "has a `num_attention_heads` of 16, which its `num_key_value_heads` of 3 does not divide",
        ),
        (READER.replace("silu", "gelu"), "has a `hidden_act` of \"gelu\", where sift writes \"silu\" alone"),
        (READER.replace("\"vision_config\"", "\"vision\""), "lacks `vision_config`, the settings of its picture side"),
        (
            READER.replace("gelu_pytorch_tanh", "relu"),
            "has a `hidden_act` of \"relu\", where sift writes \"gelu_pytorch_tanh\" alone",
        ),
        (
            READER.replace("\"num_attention_heads\": 16, \"patch_size\"", "\"num_attention_heads\": 7, \"patch_size\""),
            "has a `hidden_size` of 1152, which its `num_attention_heads` of 7 does not divide",
        ),
        (
            READER.replace("\"hidden_size\": 1152", "\"hidden_size\": 1184"),
            "has a picture side whose heads are 74 wide, where a multiple of 4 is needed to place a patch by its row \
             and column",
        ),
    ];
    for (config, what) in cases {
        let said = refused(&config);
        assert_eq!(
            said.strip_prefix("the model's config.json ").and_then(|rest| rest.strip_prefix(what)),
            Some(advice),
            "{said}"
        );
    }
}

#[test]
fn a_preprocessor_sift_does_not_follow_is_refused_with_what_is_wrong() {
    let advice = ": correct that file or use another model";
    let cases = [
        (PICTURING.replace("\"min_pixels\": 112896, ", ""), "lacks `min_pixels`"),
        (PICTURING.replace("1003520", "0"), "has a `max_pixels` that is no whole number from 1 to 268435456"),
        (
            PICTURING.replace("112896", "2000000"),
            "has a `min_pixels` of 2000000, more than its `max_pixels` of 1003520",
        ),
        (
            PICTURING.replace("\"image_std\": [0.5, 0.5, 0.5]", "\"image_std\": [0.5, 0.25, 0.5]"),
            "has an `image_std` other than 0.5 for every colour, which the picture side's graph builds in",
        ),
        (
            PICTURING.replace("\"patch_size\": 14", "\"patch_size\": 16"),
            "has a `patch_size` of 16, where the model's settings say 14",
        ),
        (PICTURING.replace(", \"merge_size\": 2", ""), "has a `merge_size` of none, where the model's settings say 2"),
    ];
    for (picturing, what) in cases {
        let said = opened_with(READER, &picturing).err().map_or_else(String::new, |unfit| unfit.to_string());
        let rest = said.strip_prefix("the model's preprocessor_config.json ").and_then(|rest| rest.strip_prefix(what));
        assert_eq!(rest, Some(advice), "{said}");
    }
    let broken = opened_with(READER, "{").err().map_or_else(String::new, |unfit| unfit.to_string());
    assert!(broken.starts_with("the model's preprocessor_config.json is not JSON ("), "{broken}");
}

#[test]
fn a_folder_is_known_as_a_reader_by_the_kind_its_settings_name() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let memory = Memory::from(Arc::clone(&clock));
    memory.write(Path::new("reader/config.json"), format!("{{{READER}}}").as_bytes())?;
    memory.write(Path::new("other/config.json"), b"{\"model_type\": \"qwen3\"}")?;
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    assert!(PublishedReader::is_one(&memory, Path::new("reader"), deadline)?);
    assert!(!PublishedReader::is_one(&memory, Path::new("other"), deadline)?);
    Ok(())
}

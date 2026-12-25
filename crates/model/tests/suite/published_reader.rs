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

fn opened(config: &str) -> Result<PublishedReader, Unfit> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let memory = Memory::from(Arc::clone(&clock));
    memory.write(Path::new("model/config.json"), format!("{{{config}}}").as_bytes())?;
    memory.write(Path::new("model/tokenizer.json"), b"{}")?;
    PublishedReader::open(&memory, Path::new("model"), Deadline::within(clock.as_ref(), Duration::from_secs(60)))
}

fn refused(config: &str) -> String {
    opened(config).err().map_or_else(String::new, |unfit| unfit.to_string())
}

#[test]
fn a_published_reader_gives_the_shape_of_its_decoder_and_where_its_weights_lie() -> Tested {
    let reader = opened(READER)?;
    let sight =
        SightShape { layers: 27, hidden: 1152, heads: 16, patch: 14, side: 27, merge: 2, eps: 1.0e-6, theta: 10_000.0 };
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
    assert_eq!(reader.shape.sections(), [16, 24, 24]);
    assert_eq!(reader.weights(), Path::new("model").join("model.safetensors"));
    assert_eq!(reader.tokenizer, b"{}");
    let small = ReaderShape { head_dim: 16, ..wanted };
    assert_eq!(small.sections(), [2, 3, 3]);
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

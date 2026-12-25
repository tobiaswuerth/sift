use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published_describer::{DescriberShape, PublishedDescriber, TowerShape};
use sift_model::published_reader::DecoderShape;
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::tiny_describer::{describer_config, describer_processing};

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Laid {
    memory: Memory,
    deadline: Deadline,
}

fn laid(config: &str, processing: &str) -> Result<Laid, Unfit> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(60));
    let memory = Memory::from(clock);
    memory.write(Path::new("model/config.json"), config.as_bytes())?;
    memory.write(Path::new("model/processor_config.json"), processing.as_bytes())?;
    memory.write(Path::new("model/tokenizer.json"), b"{}")?;
    Ok(Laid { memory, deadline })
}

fn opened(config: &str, processing: &str) -> Result<PublishedDescriber, Unfit> {
    let laid = laid(config, processing)?;
    PublishedDescriber::open(&laid.memory, Path::new("model"), laid.deadline)
}

fn refused(config: &str, processing: &str) -> String {
    opened(config, processing).err().map_or_else(String::new, |unfit| unfit.to_string())
}

#[test]
fn a_published_describer_gives_the_shapes_of_its_two_sides() -> Tested {
    let describer = opened(&describer_config(), &describer_processing())?;
    let decoder =
        DecoderShape { layers: 2, hidden: 32, heads: 4, kv_heads: 2, head_dim: 16, eps: 1.0e-2, theta: 100.0 };
    let tower = TowerShape {
        layers: 2,
        hidden: 16,
        heads: 2,
        patch: 2,
        merge: 2,
        longest: 24,
        eps: 1.0e-5,
        theta: 50.0,
        middle: [0.5, 0.4, 0.3],
        spread: [0.2, 0.3, 0.4],
    };
    assert_eq!(describer.shape, DescriberShape { decoder, tower });
    let unsaid = describer_config().replace("\"vision_feature_layer\": -1, ", "");
    assert_ne!(unsaid, describer_config());
    assert_eq!(opened(&unsaid, &describer_processing())?.shape, describer.shape);
    assert_eq!(describer.weights(), Path::new("model").join("model.safetensors"));
    assert_eq!(describer.tokenizer, b"{}");
    let laid = laid(&describer_config(), &describer_processing())?;
    assert!(PublishedDescriber::is_one(&laid.memory, Path::new("model"), laid.deadline)?);
    laid.memory.write(Path::new("other/config.json"), b"{\"model_type\": \"qwen3\"}")?;
    assert!(!PublishedDescriber::is_one(&laid.memory, Path::new("other"), laid.deadline)?);
    Ok(())
}

#[test]
fn a_describer_that_sift_does_not_write_is_refused_with_what_is_wrong() {
    let config = describer_config();
    let changed = |from: &str, to: &str| config.replacen(from, to, 1);
    let cases = [
        (changed("\"text_config\"", "\"words\""), "lacks `text_config`, the settings of one side"),
        (changed("\"vision_config\"", "\"vision\""), "lacks `vision_config`, the settings of one side"),
        (
            changed("\"qwen3\"", "\"modernbert\""),
            "has a `model_type` of \"modernbert\", where sift writes \"qwen3\" alone",
        ),
        (changed("\"tie_word_embeddings\": true", "\"tie\": true"), "does not set `tie_word_embeddings`, where"),
        (changed("\"head_dim\": 16", "\"head_dim\": 24"), "has a `head_dim` of 24, where a multiple of 16"),
        (changed("\"pixtral\"", "\"siglip\""), "has a `model_type` of \"siglip\", where sift writes \"pixtral\" alone"),
        (changed("\"gelu\"", "\"relu\""), "has a `projector_hidden_act` of \"relu\", where sift writes \"gelu\""),
        (changed("projector_bias\": false", "projector_bias\": true"), "sets `multimodal_projector_bias`, where"),
        (changed("\"vision_feature_layer\": -1", "\"vision_feature_layer\": -2"), "takes its picture from an earlier"),
        (changed("\"num_attention_heads\": 2", "\"num_attention_heads\": 3"), "which its `num_attention_heads` of 3"),
        (
            changed("\"num_attention_heads\": 2", "\"num_attention_heads\": 8"),
            "whose heads are 2 wide, where a multiple",
        ),
        (changed("\"patch_size\": 2", "\"patch_size\": 0"), "has a `patch_size` of 0, where 1 to 64"),
        (changed("\"spatial_merge_size\": 2", "\"spatial_merge_size\": 9"), "has a `spatial_merge_size` of 9, where"),
        (
            changed("\"pixtral\"", "\"pixtral\", \"rope_scaling\": {\"type\": \"linear\"}"),
            "by the rule `linear`, which",
        ),
        (changed("\"qwen3\"", "\"qwen3\", \"rope_scaling\": {\"type\": \"yarn\"}"), "by the rule `yarn`, which"),
        ("{".to_owned(), "is not JSON"),
    ];
    for (settings, what) in cases {
        let said = refused(&settings, &describer_processing());
        assert!(said.starts_with("the model's config.json ") && said.contains(what), "{what}: {said}");
    }
}

#[test]
fn a_describer_whose_pictures_are_made_ready_otherwise_is_refused() {
    let processing = describer_processing();
    let changed = |from: &str, to: &str| processing.replacen(from, to, 1);
    let cases = [
        (changed("\"image_processor\"", "\"pictures\""), "lacks `image_processor`, by which a picture"),
        (changed("\"patch_size\": 2", "\"patch_size\": 3"), "has a `patch_size` other than the 2 of the model's"),
        (changed("\"spatial_merge_size\": 2", "\"merge\": 2"), "has a `spatial_merge_size` other than the 2 of the"),
        (
            changed("0.00392156862745098", "0.0078"),
            "has a `rescale_factor` of 0.0078, where sift divides a colour by 255",
        ),
        (changed("\"longest_edge\": 24", "\"longest_edge\": 3"), "has no `longest_edge` from one block of patches to"),
        (
            changed("\"longest_edge\": 24", "\"longest_edge\": 4097"),
            "has no `longest_edge` from one block of patches to",
        ),
        (changed("[0.5, 0.4, 0.3]", "[0.5, 0.4]"), "has an `image_mean` that is no list of 3 numbers above 0"),
        (changed("[0.2, 0.3, 0.4]", "[0.2, 0.0, 0.4]"), "has an `image_std` that is no list of 3 numbers above 0"),
        ("{".to_owned(), "is not JSON"),
    ];
    for (settings, what) in cases {
        let said = refused(&describer_config(), &settings);
        assert!(said.starts_with("the model's processor_config.json ") && said.contains(what), "{what}: {said}");
    }
}

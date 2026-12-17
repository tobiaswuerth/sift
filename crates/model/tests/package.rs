use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_model::package::{Family, Package, Pooling, Unfit};
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

const QWEN: &str = "\"model_type\": \"qwen3\", \"num_hidden_layers\": 2, \"hidden_size\": 16, \
    \"num_attention_heads\": 4, \"num_key_value_heads\": 2, \"head_dim\": 4, \"rms_norm_eps\": 1e-6, \
    \"rope_theta\": 1000000.0, \"max_position_embeddings\": 2048, \"pad_token_id\": 7";
const BASE: &str = "\"model_type\": \"modernbert\", \"num_hidden_layers\": 3, \"hidden_size\": 32, \
    \"num_attention_heads\": 4";

fn opened(files: &[(&str, &str)]) -> Result<Package, Unfit> {
    let clock = Arc::new(Still::default());
    let memory = Memory::new(clock.clone());
    for (name, text) in files.iter().chain(&[("tokenizer.json", "{}")]) {
        memory.write(&Path::new("model").join(name), text.as_bytes())?;
    }
    Package::open(&memory, Path::new("model"), Deadline::within(clock.as_ref(), Duration::from_secs(60)))
}

fn config(body: &str) -> String {
    format!("{{{body}}}")
}

fn with(body: &str, extra: &[(&str, &str)]) -> Result<Package, Unfit> {
    let text = config(body);
    let mut files = vec![("config.json", text.as_str())];
    files.extend_from_slice(extra);
    opened(&files)
}

#[test]
fn a_qwen3_config_gives_its_shape_and_defaults_to_last_token_pooling() -> Tested {
    let package = with(QWEN, &[])?;
    let shape = &package.shape;
    assert_eq!((shape.family, shape.layers, shape.hidden, shape.heads), (Family::Qwen3, 2, 16, 4));
    assert_eq!((shape.kv_heads, shape.head_dim, shape.window, shape.pad, shape.prefix), (2, 4, 0, 7, ""));
    assert_eq!((shape.eps, shape.theta_full, shape.theta_near), (1e-6, 1_000_000.0, 1_000_000.0));
    assert_eq!(shape.full, [true, true]);
    let recipe = &package.recipe;
    assert_eq!((recipe.pooling, recipe.ranks, recipe.width, recipe.most_tokens), (Pooling::Last, false, 16, 2048));
    assert_eq!((recipe.query.as_str(), recipe.passage.as_str()), ("", ""));
    assert_eq!(package.weights(), Path::new("model").join("model.safetensors"));
    Ok(())
}

#[test]
fn missing_numbers_fall_back_to_what_the_other_numbers_imply() -> Tested {
    let package = with(
        "\"model_type\": \"qwen3\", \"num_hidden_layers\": 1, \"hidden_size\": 48, \"num_attention_heads\": 6",
        &[],
    )?;
    let shape = &package.shape;
    assert_eq!((shape.kv_heads, shape.head_dim, shape.eps, shape.pad), (6, 8, 1e-5, 0));
    assert_eq!((shape.theta_full, shape.window), (10_000.0, 0));
    assert_eq!(package.recipe.most_tokens, 512);
    let zero = with(
        "\"model_type\": \"qwen3\", \"num_hidden_layers\": 1, \"hidden_size\": 8, \"num_attention_heads\": 0",
        &[],
    )?;
    assert_eq!((zero.shape.heads, zero.shape.kv_heads), (1, 1));
    Ok(())
}

#[test]
fn the_token_limit_is_capped_at_8192() -> Tested {
    let long = with(&format!("{QWEN}, \"max_position_embeddings\": 40960"), &[])?;
    assert_eq!(long.recipe.most_tokens, 8192);
    Ok(())
}

#[test]
fn a_modernbert_config_with_layer_types_marks_the_sliding_layers() -> Tested {
    let body = format!(
        "{BASE}, \"layer_types\": [\"full_attention\", \"sliding_attention\", \"full_attention\"], \
         \"local_attention\": 128, \"global_rope_theta\": 160000.0, \"local_rope_theta\": 10000.0, \"norm_eps\": 1e-5"
    );
    let shape = with(&body, &[])?.shape;
    assert_eq!((shape.family, shape.full, shape.window), (Family::ModernBert, vec![true, false, true], 128));
    assert_eq!((shape.theta_full, shape.theta_near, shape.eps, shape.prefix), (160_000.0, 10_000.0, 1e-5, ""));
    Ok(())
}

#[test]
fn global_attention_every_n_layers_marks_every_nth_layer_full() -> Tested {
    let seven = BASE.replace("\"num_hidden_layers\": 3", "\"num_hidden_layers\": 7");
    let every_third = with(&format!("{seven}, \"global_attn_every_n_layers\": 3"), &[])?;
    assert_eq!(every_third.shape.full, [true, false, false, true, false, false, true]);
    let never_zero = with(&format!("{seven}, \"global_attn_every_n_layers\": 0"), &[])?;
    assert_eq!(never_zero.shape.full, [true; 7]);
    let unnamed = with(&seven, &[])?;
    assert_eq!(unnamed.shape.full, [true; 7]);
    Ok(())
}

#[test]
fn a_sequence_classification_config_ranks_with_one_score_and_a_model_prefix() -> Tested {
    let ranker = format!("{BASE}, \"architectures\": [\"ModernBertForSequenceClassification\"]");
    let plain = with(&ranker, &[])?;
    assert_eq!((plain.recipe.ranks, plain.recipe.width, plain.shape.prefix), (true, 1, "model."));
    assert_eq!(plain.recipe.pooling, Pooling::Mean);
    let cls = with(&format!("{ranker}, \"classifier_pooling\": \"cls\""), &[])?;
    assert_eq!(cls.recipe.pooling, Pooling::First);
    let mean = with(&format!("{ranker}, \"classifier_pooling\": \"mean\""), &[])?;
    assert_eq!(mean.recipe.pooling, Pooling::Mean);
    let embedder = with(&format!("{BASE}, \"architectures\": [\"ModernBertModel\"]"), &[])?;
    assert_eq!((embedder.recipe.ranks, embedder.recipe.width, embedder.shape.prefix), (false, 32, ""));
    Ok(())
}

#[test]
fn a_bert_family_config_counts_positions_minus_the_pad_offset() -> Tested {
    for named in ["bert", "roberta", "xlm-roberta"] {
        let body = format!(
            "\"model_type\": \"{named}\", \"num_hidden_layers\": 2, \"hidden_size\": 8, \
             \"num_attention_heads\": 2, \"max_position_embeddings\": 514, \"pad_token_id\": 1"
        );
        let package = with(&body, &[])?;
        assert_eq!((package.shape.family, package.recipe.most_tokens), (Family::Bert, 512), "{named}");
    }
    let unpadded = with(&BASE.replace("modernbert", "bert"), &[])?;
    assert_eq!(unpadded.recipe.most_tokens, 511);
    let tiny = with(
        &format!("{} , \"max_position_embeddings\": 1, \"pad_token_id\": 5", BASE.replace("modernbert", "bert")),
        &[],
    )?;
    assert_eq!(tiny.recipe.most_tokens, 0);
    Ok(())
}

#[test]
fn a_pooling_file_picks_last_first_or_mean_pooling() -> Tested {
    let cases = [
        ("\"pooling_mode_lasttoken\": true", Pooling::Last),
        ("\"pooling_mode_cls_token\": true", Pooling::First),
        ("\"pooling_mode_mean_tokens\": true", Pooling::Mean),
        ("\"pooling_mode_cls_token\": false", Pooling::Mean),
        ("\"pooling_mode_cls_token\": true, \"pooling_mode_lasttoken\": true", Pooling::Last),
    ];
    for (modes, expected) in cases {
        let pooling = config(modes);
        let package = with(QWEN, &[("1_Pooling/config.json", pooling.as_str())])?;
        assert_eq!(package.recipe.pooling, expected, "{modes}");
        let encoder = with(BASE, &[("1_Pooling/config.json", pooling.as_str())])?;
        assert_eq!(encoder.recipe.pooling, expected, "{modes}");
    }
    assert_eq!(with(BASE, &[])?.recipe.pooling, Pooling::Mean);
    Ok(())
}

#[test]
fn prompts_come_from_the_sentence_transformers_config() -> Tested {
    let prompts = "{\"prompts\": {\"query\": \"Query: \", \"document\": \"Passage: \", \"other\": \"x\"}}";
    let both = with(QWEN, &[("config_sentence_transformers.json", prompts)])?;
    assert_eq!((both.recipe.query.as_str(), both.recipe.passage.as_str()), ("Query: ", "Passage: "));
    let only = "{\"prompts\": {\"query\": \"Q \"}}";
    let one = with(QWEN, &[("config_sentence_transformers.json", only)])?;
    assert_eq!((one.recipe.query.as_str(), one.recipe.passage.as_str()), ("Q ", ""));
    let none = with(QWEN, &[("config_sentence_transformers.json", "{}")])?;
    assert_eq!((none.recipe.query.as_str(), none.recipe.passage.as_str()), ("", ""));
    Ok(())
}

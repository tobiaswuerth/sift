use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published::{Family, Published, Recipe, Shape};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

pub(crate) const QWEN: &str = "\"model_type\": \"qwen3\", \"use_bidirectional_attention\": true, \
    \"num_hidden_layers\": 2, \"hidden_size\": 48, \"num_attention_heads\": 6, \"num_key_value_heads\": 2, \
    \"head_dim\": 4, \"rms_norm_eps\": 1e-6, \"rope_theta\": 1000000.0, \"max_position_embeddings\": 2048";
pub(crate) const MODERN: &str = "\"model_type\": \"modernbert\", \"num_hidden_layers\": 3, \"hidden_size\": 32, \
    \"num_attention_heads\": 4, \"norm_eps\": 1e-5, \"local_attention\": 128, \"hidden_activation\": \"gelu\", \
    \"layer_types\": [\"full_attention\", \"sliding_attention\", \"full_attention\"], \
    \"rope_parameters\": {\"full_attention\": {\"rope_theta\": 160000, \"rope_type\": \"default\"}, \
    \"sliding_attention\": {\"rope_theta\": 20000, \"rope_type\": \"default\"}}, \"max_position_embeddings\": 7999";
const RANKS: &str = "\"architectures\": [\"ModernBertForSequenceClassification\"], \"classifier_pooling\": \"mean\", \
    \"classifier_activation\": \"gelu\"";
pub(crate) const POOLING: &str = "1_Pooling/config.json";
const MEAN: &str = "{\"pooling_mode_mean_tokens\": true, \"pooling_mode_cls_token\": false}";

fn opened(files: &[(&str, &str)]) -> Result<Published, Unfit> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let memory = Memory::from(Arc::clone(&clock));
    for (name, text) in files.iter().chain(&[("tokenizer.json", "{}")]) {
        memory.write(&Path::new("model").join(name), text.as_bytes())?;
    }
    Published::open(&memory, Path::new("model"), Deadline::within(clock.as_ref(), Duration::from_secs(60)))
}

pub(crate) fn config(body: &str) -> String {
    format!("{{{body}}}")
}

pub(crate) fn ranker() -> String {
    format!("{MODERN}, {RANKS}")
}

pub(crate) fn bare(body: &str, extra: &[(&str, &str)]) -> Result<Published, Unfit> {
    let text = config(body);
    let mut files = vec![("config.json", text.as_str())];
    files.extend_from_slice(extra);
    opened(&files)
}

pub(crate) fn with(body: &str, extra: &[(&str, &str)]) -> Result<Published, Unfit> {
    let mut files = vec![(POOLING, MEAN)];
    files.extend_from_slice(extra);
    bare(body, &files)
}

#[test]
fn a_qwen3_model_gives_its_shape_and_its_recipe() -> Tested {
    let package = with(QWEN, &[])?;
    let shape = Shape {
        family: Family::Qwen3,
        layers: 2,
        hidden: 48,
        heads: 6,
        kv_heads: 2,
        head_dim: 4,
        eps: 1e-6,
        theta_full: 1_000_000.0,
        theta_near: 1_000_000.0,
        window: 0,
        full: vec![true, true],
    };
    let recipe = Recipe { ranks: false, pooled: 48, most_tokens: 2048, query: String::new(), passage: String::new() };
    assert_eq!((package.shape, package.recipe), (shape, recipe));
    assert_eq!((package.folder.as_path(), package.tokenizer.as_slice()), (Path::new("model"), b"{}".as_slice()));
    Ok(())
}

#[test]
fn a_modernbert_ranker_gives_its_shape_and_its_recipe_without_a_pooling_file() -> Tested {
    let package = bare(&ranker(), &[])?;
    let shape = Shape {
        family: Family::ModernBert,
        layers: 3,
        hidden: 32,
        heads: 4,
        kv_heads: 4,
        head_dim: 8,
        eps: 1e-5,
        theta_full: 160_000.0,
        theta_near: 20_000.0,
        window: 128,
        full: vec![true, false, true],
    };
    let recipe = Recipe { ranks: true, pooled: 32, most_tokens: 512, query: String::new(), passage: String::new() };
    assert_eq!((package.shape, package.recipe), (shape, recipe));
    Ok(())
}

#[test]
fn the_weights_lie_in_the_models_folder() -> Tested {
    assert_eq!(with(QWEN, &[])?.weights(), Path::new("model").join("model.safetensors"));
    Ok(())
}

#[test]
fn a_qwen3_model_states_its_heads_and_a_modernbert_derives_them() -> Tested {
    let stated = with(QWEN, &[])?.shape;
    assert_eq!((stated.heads, stated.kv_heads, stated.head_dim), (6, 2, 4));
    for key in ["num_key_value_heads", "head_dim"] {
        let unsaid = with(&QWEN.replace(&format!("\"{key}\""), "\"unread\""), &[]).err();
        assert_eq!(unsaid, Some(Unfit::Config(format!("lacks `{key}`"))), "{key}");
    }
    let derived = with(&format!("{MODERN}, \"num_key_value_heads\": 2, \"head_dim\": 4"), &[])?.shape;
    assert_eq!((derived.heads, derived.kv_heads, derived.head_dim), (4, 4, 8));
    Ok(())
}

#[test]
fn an_embedder_reads_at_most_8192_tokens_and_a_ranker_512() -> Tested {
    for (places, embedded, ranked) in
        [(511, 511, 511), (512, 512, 512), (513, 513, 512), (8192, 8192, 512), (8193, 8192, 512)]
    {
        let stated = format!("\"max_position_embeddings\": {places}");
        assert_eq!(with(&format!("{QWEN}, {stated}"), &[])?.recipe.most_tokens, embedded, "{places}");
        assert_eq!(with(&format!("{MODERN}, {stated}"), &[])?.recipe.most_tokens, embedded, "{places}");
        assert_eq!(bare(&format!("{}, {stated}", ranker()), &[])?.recipe.most_tokens, ranked, "{places}");
    }
    Ok(())
}

#[test]
fn only_an_architecture_for_sequence_classification_ranks() -> Tested {
    let cases = [
        ("[\"ModernBertForSequenceClassification\"]", true),
        ("[\"Other\", \"ModernBertForSequenceClassification\"]", true),
        ("[\"ModernBertModel\"]", false),
        ("[\"ModernBertForSequenceClassificationHead\"]", false),
        ("[]", false),
        ("\"ModernBertForSequenceClassification\"", false),
    ];
    for (named, ranks) in cases {
        let body = format!("{MODERN}, \"classifier_pooling\": \"mean\", \"architectures\": {named}");
        assert_eq!(with(&body, &[])?.recipe.ranks, ranks, "{named}");
    }
    Ok(())
}

#[test]
fn prompts_come_from_the_sentence_transformers_config() -> Tested {
    let cases = [
        (
            "{\"prompts\": {\"query\": \"Query: \", \"document\": \"Passage: \", \"other\": \"x\"}}",
            "Query: ",
            "Passage: ",
        ),
        ("{\"prompts\": {\"query\": \"Q \"}}", "Q ", ""),
        ("{\"prompts\": {\"document\": \"D \"}}", "", "D "),
        ("{}", "", ""),
    ];
    for (prompts, query, passage) in cases {
        let recipe = with(QWEN, &[("config_sentence_transformers.json", prompts)])?.recipe;
        assert_eq!((recipe.query.as_str(), recipe.passage.as_str()), (query, passage), "{prompts}");
    }
    Ok(())
}

#[test]
fn prompts_that_sift_would_put_before_no_text_refuse_the_model() -> Tested {
    let unused = |side: &str, name: &str| {
        format!("gives no words to a prompt {side}, and its prompt `{name}` would stand before no text")
    };
    let chosen = |name: &str, side: &str| {
        let set = format!("sets `default_prompt_name` to `{name}` and gives no words to a prompt {side}");
        format!("{set}, so that sift would put none where the model does")
    };
    let (query, passage) = ("`query`", "`document` or `passage`");
    let cases = [
        ("{\"prompts\": {\"search_query\": \"q: \", \"search_document\": \"d: \"}}", unused(query, "search_query")),
        ("{\"prompts\": {\"query\": \"q: \", \"corpus\": \"c: \"}}", unused(passage, "corpus")),
        ("{\"prompts\": {\"passage\": \"p: \", \"search_query\": \"q: \"}}", unused(query, "search_query")),
        ("{\"prompts\": {\"query\": \"\", \"web\": \"w: \"}, \"default_prompt_name\": \"web\"}", chosen("web", query)),
        ("{\"prompts\": {\"query\": \"q: \"}, \"default_prompt_name\": \"query\"}", chosen("query", passage)),
        ("{\"prompts\": {\"document\": \"d: \"}, \"default_prompt_name\": \"document\"}", chosen("document", query)),
        (
            "{\"prompts\": {\"query\": \"\", \"document\": \"\", \"search_query\": \"q: \", \"search_document\": \"d: \"}}",
            unused(query, "search_query"),
        ),
        (
            "{\"prompts\": {\"query\": \"\", \"document\": \"\", \"web\": \"w: \"}, \"default_prompt_name\": \"web\"}",
            chosen("web", query),
        ),
        ("{\"default_prompt_name\": \"web\"}", chosen("web", query)),
        ("{\"default_prompt_name\": 7}", chosen("", query)),
    ];
    for (prompts, what) in cases {
        let refused = with(QWEN, &[("config_sentence_transformers.json", prompts)]).err();
        assert_eq!(refused, Some(Unfit::Setting { name: "config_sentence_transformers.json", what }), "{prompts}");
    }
    for prompts in [
        "{\"prompts\": {}, \"default_prompt_name\": null}",
        "{\"prompts\": {\"other\": \"\"}}",
        "{\"prompts\": {\"query\": \"\"}, \"default_prompt_name\": \"query\"}",
        "{\"prompts\": {\"query\": \"\", \"document\": \"\"}, \"default_prompt_name\": \"document\"}",
    ] {
        let recipe = with(QWEN, &[("config_sentence_transformers.json", prompts)])?.recipe;
        assert_eq!((recipe.query.as_str(), recipe.passage.as_str()), ("", ""), "{prompts}");
    }
    Ok(())
}

const HOSTILE_ROUNDS: u32 = 400;
const HOSTILE_SEED: u64 = 0x4d04_0004;
const HOSTILE_TOKENS: [&str; 8] = ["-1", "18446744073709551615", "1e400", "null", "[]", "\"\\u0000\"", "{}", "0"];

fn hostile_config(seeded: &mut Seeded) -> String {
    let base = if seeded.below(2) == 0 { QWEN } else { MODERN };
    let mut parts: Vec<String> = base.split(", ").map(str::to_owned).collect();
    for _ in 0..=seeded.below(3) {
        let at = usize::try_from(seeded.below(u64::try_from(parts.len()).unwrap_or(1))).unwrap_or(0);
        let value = HOSTILE_TOKENS.get(usize::try_from(seeded.below(8)).unwrap_or(0)).copied().unwrap_or("0");
        if let Some(part) = parts.get_mut(at) {
            let key = part.split(':').next().unwrap_or_default().to_owned();
            *part = if seeded.below(6) == 0 { String::new() } else { format!("{key}: {value}") };
        }
    }
    parts.retain(|part| !part.is_empty());
    config(&parts.join(", "))
}

#[test]
fn hostile_model_folders_are_refused() {
    let mut seeded = Seeded::new(HOSTILE_SEED);
    let (mut read, mut refused) = (0_u32, 0_u32);
    for _ in 0..HOSTILE_ROUNDS {
        let text = hostile_config(&mut seeded);
        let extra = String::from_utf8_lossy(&seeded.bytes(8)).into_owned();
        let modules = if seeded.below(2) == 0 { extra.as_str() } else { "{}" };
        match opened(&[("config.json", text.as_str()), (POOLING, MEAN), ("modules.json", modules)]) {
            Ok(package) => {
                let shape = package.shape;
                assert!(shape.heads >= 1 && shape.kv_heads >= 1 && shape.full.len() == shape.layers, "{text}");
                read += 1;
            }
            Err(unfit) => {
                assert!(unfit.to_string().contains("model"), "{unfit}");
                refused += 1;
            }
        }
    }
    assert!(read > 0 && refused > 0, "{read} read, {refused} refused");
}

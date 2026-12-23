use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published::{Family, Pooling, Published};
use sift_model::unfit::Unfit;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

pub(crate) const QWEN: &str = "\"model_type\": \"qwen3\", \"num_hidden_layers\": 2, \"hidden_size\": 16, \
    \"num_attention_heads\": 4, \"num_key_value_heads\": 2, \"head_dim\": 4, \"rms_norm_eps\": 1e-6, \
    \"rope_theta\": 1000000.0, \"max_position_embeddings\": 2048, \"pad_token_id\": 7";
const BASE: &str = "\"model_type\": \"modernbert\", \"num_hidden_layers\": 3, \"hidden_size\": 32, \
    \"num_attention_heads\": 4";

fn opened(files: &[(&str, &str)]) -> Result<Published, Unfit> {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let memory = Memory::from(Arc::clone(&clock));
    for (name, text) in files.iter().chain(&[("tokenizer.json", "{}")]) {
        memory.write(&Path::new("model").join(name), text.as_bytes())?;
    }
    Published::open(&memory, Path::new("model"), Deadline::within(clock.as_ref(), Duration::from_secs(60)))
}

fn config(body: &str) -> String {
    format!("{{{body}}}")
}

pub(crate) fn with(body: &str, extra: &[(&str, &str)]) -> Result<Published, Unfit> {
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
    assert_eq!((shape.kv_heads, shape.head_dim, shape.window, shape.pad), (2, 4, 0, 7));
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
    assert_eq!((shape.theta_full, shape.theta_near, shape.eps), (160_000.0, 10_000.0, 1e-5));
    Ok(())
}

#[test]
fn rope_parameters_give_the_theta_of_each_attention_kind() -> Tested {
    let body = format!(
        "{BASE}, \"layer_types\": [\"full_attention\", \"sliding_attention\", \"full_attention\"], \
         \"local_attention\": 128, \"rope_parameters\": {{\"full_attention\": {{\"rope_theta\": 160000, \
         \"rope_type\": \"default\"}}, \"sliding_attention\": {{\"rope_theta\": 20000, \"rope_type\": \"default\"}}}}"
    );
    let shape = with(&body, &[])?.shape;
    assert_eq!((shape.theta_full, shape.theta_near), (160_000.0, 20_000.0));
    Ok(())
}

#[test]
fn a_ranking_modernbert_keeps_at_most_512_tokens() -> Tested {
    let ranker = format!(
        "{BASE}, \"max_position_embeddings\": 8192, \"architectures\": [\"ModernBertForSequenceClassification\"]"
    );
    assert_eq!(with(&ranker, &[])?.recipe.most_tokens, 512);
    let embedder = format!("{BASE}, \"max_position_embeddings\": 8192, \"architectures\": [\"ModernBertModel\"]");
    assert_eq!(with(&embedder, &[])?.recipe.most_tokens, 8192);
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
fn a_sequence_classification_config_ranks_with_one_score() -> Tested {
    let ranker = format!("{BASE}, \"architectures\": [\"ModernBertForSequenceClassification\"]");
    let plain = with(&ranker, &[])?;
    assert_eq!((plain.recipe.ranks, plain.recipe.width), (true, 1));
    assert_eq!(plain.recipe.pooling, Pooling::Mean);
    let cls = with(&format!("{ranker}, \"classifier_pooling\": \"cls\""), &[])?;
    assert_eq!(cls.recipe.pooling, Pooling::First);
    let mean = with(&format!("{ranker}, \"classifier_pooling\": \"mean\""), &[])?;
    assert_eq!(mean.recipe.pooling, Pooling::Mean);
    let embedder = with(&format!("{BASE}, \"architectures\": [\"ModernBertModel\"]"), &[])?;
    assert_eq!((embedder.recipe.ranks, embedder.recipe.width), (false, 32));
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
    );
    let refused = tiny.err().map(|unfit| unfit.to_string());
    assert!(
        refused
            .as_ref()
            .is_some_and(|reason| reason.contains("max_position_embeddings") && reason.contains("pad index 5")),
        "{refused:?}"
    );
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

fn wide(pooled: &str, declared: &str) -> Result<Published, Unfit> {
    let pooling = config(&format!("\"word_embedding_dimension\": {pooled}, \"pooling_mode_lasttoken\": true"));
    let body =
        if declared.is_empty() { QWEN.to_owned() } else { format!("{QWEN}, \"matryoshka_dimensions\": {declared}") };
    with(&body, &[("1_Pooling/config.json", pooling.as_str())])
}

#[test]
fn a_model_of_1024_dimensions_or_fewer_keeps_them_all_whatever_it_declares() -> Tested {
    let exact = wide("1024", "[256, 512, 1024]")?.recipe;
    assert_eq!((exact.pooled, exact.width), (1024, 1024));
    let fewer = wide("768", "[128, 256]")?.recipe;
    assert_eq!((fewer.pooled, fewer.width), (768, 768));
    Ok(())
}

#[test]
fn a_model_wider_than_1024_keeps_the_largest_declared_dimensions_that_fit() -> Tested {
    let cases = [
        ("[256, 512, 1024, 2048]", 1024),
        ("[2048]", 2048),
        ("[]", 2048),
        ("[0, 4096, 512]", 512),
        ("[0, 4096]", 2048),
        ("[1]", 1),
        ("[\"512\", 256]", 256),
        ("512", 2048),
    ];
    for (declared, kept) in cases {
        let recipe = wide("2048", declared)?.recipe;
        assert_eq!((recipe.pooled, recipe.width), (2048, kept), "{declared}");
    }
    let undeclared = wide("2048", "")?.recipe;
    assert_eq!((undeclared.pooled, undeclared.width), (2048, 2048));
    let just_above = wide("1025", "[1024, 2048]")?.recipe;
    assert_eq!((just_above.pooled, just_above.width), (1025, 1024));
    Ok(())
}

#[test]
fn a_pooling_dimension_of_zero_or_none_falls_back_to_the_hidden_size() -> Tested {
    for pooled in ["0", "-3", "\"many\""] {
        let recipe = wide(pooled, "[8]")?.recipe;
        assert_eq!((recipe.pooled, recipe.width), (16, 16), "{pooled}");
    }
    let unstated = with(QWEN, &[("1_Pooling/config.json", "{\"pooling_mode_lasttoken\": true}")])?.recipe;
    assert_eq!((unstated.pooled, unstated.width), (16, 16));
    let no_file = with(QWEN, &[])?.recipe;
    assert_eq!((no_file.pooled, no_file.width), (16, 16));
    Ok(())
}

#[test]
fn a_ranker_keeps_one_dimension_whatever_its_pooling_and_declarations_say() -> Tested {
    let ranker =
        format!("{BASE}, \"architectures\": [\"ModernBertForSequenceClassification\"], \"matryoshka_dimensions\": [8]");
    let pooling = config("\"word_embedding_dimension\": 2048, \"pooling_mode_cls_token\": true");
    let recipe = with(&ranker, &[("1_Pooling/config.json", pooling.as_str())])?.recipe;
    assert_eq!((recipe.ranks, recipe.width, recipe.pooled), (true, 1, 2048));
    Ok(())
}

#[test]
fn a_qwen3_config_is_causal_unless_it_asks_to_read_both_ways() -> Tested {
    let cases = [
        ("", true),
        (", \"use_bidirectional_attention\": false", true),
        (", \"use_bidirectional_attention\": true", false),
    ];
    for (flag, causal) in cases {
        let package = with(&format!("{QWEN}{flag}"), &[])?;
        assert_eq!((package.shape.family, package.shape.causal), (Family::Qwen3, causal), "{flag}");
        let named = QWEN.replace("\"qwen3\"", "\"bidirectional_pplx_qwen3\"");
        let other = with(&format!("{named}{flag}"), &[])?;
        assert_eq!((other.shape.family, other.shape.causal), (Family::Qwen3, causal), "{flag}");
    }
    let odd = with(&format!("{QWEN}, \"use_bidirectional_attention\": \"true\""), &[])?;
    assert!(odd.shape.causal);
    Ok(())
}

#[test]
fn an_encoder_config_is_never_causal() -> Tested {
    for flag in ["", ", \"use_bidirectional_attention\": false", ", \"use_bidirectional_attention\": true"] {
        for named in ["modernbert", "bert", "roberta", "xlm-roberta"] {
            let body = format!("{}{flag}", BASE.replace("modernbert", named));
            assert!(!with(&body, &[])?.shape.causal, "{named}{flag}");
        }
    }
    Ok(())
}

#[test]
fn a_modules_file_of_known_steps_squashes_only_with_a_flexible_quantizer() -> Tested {
    let steps = |types: &[&str]| {
        let objects: Vec<String> = types.iter().map(|named| format!("{{\"type\": \"{named}\"}}")).collect();
        format!("[{}]", objects.join(", "))
    };
    let plain =
        steps(&["sentence_transformers.models.Transformer", "sentence_transformers.models.Pooling", "Normalize"]);
    assert!(!with(QWEN, &[("modules.json", plain.as_str())])?.recipe.squashed);
    let quantized = steps(&["a.Transformer", "a.Pooling", "st_quantize.FlexibleQuantizer"]);
    assert!(with(QWEN, &[("modules.json", quantized.as_str())])?.recipe.squashed);
    assert!(!with(QWEN, &[])?.recipe.squashed);
    assert!(!with(QWEN, &[("modules.json", "[]")])?.recipe.squashed);
    assert!(!with(QWEN, &[("modules.json", "{}")])?.recipe.squashed);
    Ok(())
}

const HOSTILE_ROUNDS: u32 = 400;
const HOSTILE_SEED: u64 = 0x4d04_0004;
const HOSTILE_TOKENS: [&str; 8] = ["-1", "18446744073709551615", "1e400", "null", "[]", "\"\\u0000\"", "{}", "0"];

fn hostile_config(seeded: &mut Seeded) -> String {
    let mut parts: Vec<String> = QWEN.split(", ").map(str::to_owned).collect();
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
        let pooling = if seeded.below(2) == 0 { extra.as_str() } else { "{}" };
        match opened(&[("config.json", text.as_str()), ("modules.json", pooling)]) {
            Ok(package) => {
                assert!(package.shape.heads >= 1 && package.shape.kv_heads >= 1, "{text}");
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

#[test]
fn a_config_beyond_the_sizes_that_can_be_run_is_refused_naming_its_key() -> Tested {
    for (key, most) in [("num_hidden_layers", 1024_u64), ("hidden_size", 65_536), ("num_attention_heads", 1024)] {
        let body = QWEN.replacen(&format!("\"{key}\": "), &format!("\"{key}\": {},  \"unused\": ", most + 1), 1);
        let refusal = with(&body, &[]).err().ok_or("accepted")?;
        let sentence = refusal.to_string();
        assert!(sentence.contains(key) && sentence.contains(&most.to_string()), "{sentence}");
    }
    Ok(())
}

#[test]
fn an_epsilon_that_is_present_but_not_a_usable_number_is_refused_naming_its_key() -> Tested {
    for (key, value) in
        [("rms_norm_eps", "\"tiny\""), ("layer_norm_eps", "1e300"), ("norm_eps", "null"), ("rms_norm_eps", "[]")]
    {
        let body = format!("{QWEN}, \"{key}\": {value}");
        let body = body.replacen("\"rms_norm_eps\": 1e-6, ", "", 1);
        let refusal = with(&body, &[]).err().ok_or("accepted")?;
        let Unfit::Config(what) = &refusal else { return Err(format!("{refusal}").into()) };
        assert!(what.contains(&format!("`{key}`")), "{what}");
    }
    assert_eq!(with(&format!("{BASE}, \"layer_norm_eps\": 1e-12"), &[])?.shape.eps, 1e-12);
    assert_eq!(with(BASE, &[])?.shape.eps, 1e-5);
    Ok(())
}

use sift_model::unfit::Unfit;

use crate::published::{MODERN, POOLING, QWEN, bare, config, ranker, with};

type Tested = Result<(), Box<dyn std::error::Error>>;

const PROMPTS: &str = "config_sentence_transformers.json";
const MODULES: &str = "modules.json";
const MOST_SHOWN: usize = 500;

fn setting(name: &'static str, what: &str) -> Unfit {
    Unfit::Setting { name, what: what.to_owned() }
}

fn configured(what: &str) -> Unfit {
    Unfit::Config(what.to_owned())
}

fn pooled(stated: &str) -> Result<u32, Unfit> {
    let pooling = config(&format!("\"pooling_mode\": \"mean\"{stated}"));
    Ok(bare(QWEN, &[(POOLING, pooling.as_str())])?.recipe.pooled)
}

#[test]
fn the_width_of_an_embedding_is_read_in_either_spelling_and_refused_where_the_two_differ() -> Tested {
    assert_eq!(pooled(", \"embedding_dimension\": 2048")?, 2048);
    assert_eq!(pooled(", \"word_embedding_dimension\": 2048")?, 2048);
    assert_eq!(pooled(", \"embedding_dimension\": 768, \"word_embedding_dimension\": 768")?, 768);
    assert_eq!(pooled(", \"embedding_dimension\": 0, \"word_embedding_dimension\": 768")?, 768);
    assert_eq!(pooled(", \"embedding_dimension\": null")?, 48);
    let torn = pooled(", \"embedding_dimension\": 2048, \"word_embedding_dimension\": 1024").err();
    let what = "states an `embedding_dimension` of 2048 and a `word_embedding_dimension` of 1024, which must be the \
                same";
    assert_eq!(torn, Some(setting(POOLING, what)));
    let shown = torn.ok_or("two widths were accepted")?.to_string();
    assert_eq!(shown, format!("the model's 1_Pooling/config.json {what}: correct that file or use another model"));
    Ok(())
}

#[test]
fn a_width_that_is_no_whole_number_is_told_as_that_and_not_as_unstated() {
    for key in ["embedding_dimension", "word_embedding_dimension"] {
        for value in ["\"2048\"", "2048.0", "-1", "true"] {
            let what = format!("has a `{key}` of {value}, where a whole number without quotes or a point is needed");
            assert_eq!(pooled(&format!(", \"{key}\": {value}")).err(), Some(setting(POOLING, &what)));
        }
    }
}

fn prompted(body: &str, prompts: &str) -> Result<[String; 2], Unfit> {
    let recipe = with(body, &[(PROMPTS, prompts)])?.recipe;
    Ok([recipe.query, recipe.passage])
}

#[test]
fn a_passage_prompt_is_taken_from_either_name_and_refused_where_the_two_differ() -> Tested {
    let named = |document: &str| format!("{{\"prompts\": {{\"query\": \"q: \", {document}}}}}");
    for passage in ["\"document\": \"d: \"", "\"passage\": \"d: \"", "\"document\": \"d: \", \"passage\": \"d: \""] {
        assert_eq!(prompted(QWEN, &named(passage))?, ["q: ", "d: "], "{passage}");
    }
    for unset in ["\"document\": \"\", \"passage\": \"p: \"", "\"passage\": \"p: \", \"document\": \"\""] {
        assert_eq!(prompted(QWEN, &named(unset))?, ["q: ", "p: "], "{unset}");
    }
    assert_eq!(prompted(QWEN, &named("\"document\": \"d: \", \"passage\": \"\""))?, ["q: ", "d: "]);
    let torn = prompted(QWEN, &named("\"document\": \"d: \", \"passage\": \"p: \"")).err();
    assert_eq!(torn, Some(setting(PROMPTS, "has a prompt `document` and another prompt `passage` for the same texts")));
    Ok(())
}

#[test]
fn a_prompt_that_is_no_text_or_too_long_for_a_package_is_refused_by_its_name() -> Tested {
    for (key, value) in [("query", "[\"q: \"]"), ("query", "5"), ("document", "null"), ("passage", "{}")] {
        let found = prompted(QWEN, &format!("{{\"prompts\": {{\"{key}\": {value}}}}}")).err();
        assert_eq!(found, Some(setting(PROMPTS, &format!("has a prompt `{key}` that is not text"))), "{value}");
    }
    for value in ["[]", "\"q: \"", "5"] {
        let found = prompted(QWEN, &format!("{{\"prompts\": {value}}}")).err();
        assert_eq!(found, Some(setting(PROMPTS, "has `prompts` that are not named one by one")), "{value}");
    }
    for unset in ["{}", "{\"prompts\": null}", "{\"prompts\": {}}", "{\"prompts\": {\"other\": 5}}"] {
        assert_eq!(prompted(QWEN, unset)?, ["", ""], "{unset}");
    }
    let of = |length: usize| format!("{{\"prompts\": {{\"query\": \"{}\"}}}}", "q".repeat(length));
    assert_eq!(prompted(QWEN, &of(1024))?.map(|text| text.len()), [1024, 0]);
    let what = "has a prompt `query` of 1025 bytes, more than the 1024 a package holds";
    assert_eq!(prompted(QWEN, &of(1025)).err(), Some(setting(PROMPTS, what)));
    Ok(())
}

#[test]
fn a_model_that_pools_without_its_prompt_is_refused_only_where_a_prompt_is_set() -> Tested {
    let pooling = config("\"pooling_mode\": \"mean\", \"include_prompt\": false");
    let what = "sets `include_prompt` to false, where sift averages the tokens of a prompt too";
    for key in ["query", "document"] {
        let prompts = format!("{{\"prompts\": {{\"{key}\": \"p: \"}}}}");
        let found = bare(QWEN, &[(POOLING, pooling.as_str()), (PROMPTS, prompts.as_str())]).err();
        assert_eq!(found, Some(setting(POOLING, what)), "{key}");
    }
    let empty = "{\"prompts\": {\"query\": \"\", \"document\": \"\"}}";
    assert_eq!(bare(QWEN, &[(POOLING, pooling.as_str()), (PROMPTS, empty)])?.recipe.query, "");
    assert_eq!(bare(QWEN, &[(POOLING, pooling.as_str())])?.recipe.query, "");
    assert!(bare(&ranker(), &[(POOLING, pooling.as_str())])?.recipe.ranks);
    Ok(())
}

#[test]
fn a_ranking_model_that_names_prompts_is_refused() -> Tested {
    let what = "names prompts, which sift does not put before the texts a ranking model compares";
    for key in ["query", "document", "passage"] {
        let prompts = format!("{{\"prompts\": {{\"{key}\": \"p: \"}}}}");
        assert_eq!(prompted(&ranker(), &prompts).err(), Some(setting(PROMPTS, what)), "{key}");
    }
    assert_eq!(prompted(&ranker(), "{\"prompts\": {\"query\": \"\", \"document\": \"\"}}")?, ["", ""]);
    Ok(())
}

#[test]
fn a_qwen3_model_whose_layers_read_through_a_window_is_refused() {
    let said = "reads through a sliding window, where sift writes full attention alone";
    let sliding = [
        "\"use_sliding_window\": true",
        "\"layer_types\": [\"full_attention\", \"sliding_attention\"]",
        "\"layer_types\": \"sliding_attention\"",
        "\"layer_types\": [7, \"full_attention\"]",
    ];
    for stated in sliding {
        assert_eq!(with(&format!("{QWEN}, {stated}"), &[]).err(), Some(configured(said)), "{stated}");
    }
    let full = [
        "\"use_sliding_window\": false, \"sliding_window\": 4096",
        "\"use_sliding_window\": null, \"layer_types\": null",
        "\"layer_types\": [\"full_attention\", \"full_attention\"]",
    ];
    for stated in full {
        assert_eq!(with(&format!("{QWEN}, {stated}"), &[]).err(), None, "{stated}");
    }
}

#[test]
fn a_number_written_as_text_or_with_a_point_is_told_as_that_and_not_as_lacking() {
    let whole = |key: &str, value: &str| {
        Some(configured(&format!("has a `{key}` of {value}, where a whole number without quotes or a point is needed")))
    };
    for value in ["\"1024\"", "64.0", "-1", "true"] {
        for key in ["hidden_size", "head_dim", "num_key_value_heads", "max_position_embeddings"] {
            assert_eq!(with(&format!("{QWEN}, \"{key}\": {value}"), &[]).err(), whole(key, value), "{key} {value}");
        }
    }
    let turning = "has a `rope_theta` of \"10000\", where a number without quotes is needed";
    assert_eq!(with(&format!("{QWEN}, \"rope_theta\": \"10000\""), &[]).err(), Some(configured(turning)));
    for key in ["hidden_size", "head_dim", "rope_theta"] {
        let lacking = Some(configured(&format!("lacks `{key}`")));
        assert_eq!(with(&format!("{QWEN}, \"{key}\": null"), &[]).err(), lacking, "{key}");
    }
}

#[test]
fn a_bias_set_to_zero_is_off() {
    for key in ["attention_bias", "mlp_bias", "norm_bias"] {
        assert_eq!(with(&format!("{MODERN}, \"{key}\": 0"), &[]).err(), None, "{key}");
    }
}

#[test]
fn a_file_of_a_model_longer_than_its_bound_is_refused_before_it_is_read() {
    const MOST: usize = 1 << 20;
    let spaces = |length: usize| " ".repeat(length);
    let padded = |text: &str, length: usize| format!("{text}{}", spaces(length.saturating_sub(text.len())));
    let what = "is larger than 1 MiB";
    for (name, text) in [(POOLING, "{\"pooling_mode\": \"mean\"}"), (PROMPTS, "{}"), (MODULES, "[]")] {
        let opened = |length: usize| {
            let long = padded(text, length);
            let held = [(POOLING, "{\"pooling_mode\": \"mean\"}"), (name, long.as_str())];
            bare(QWEN, held.get(usize::from(name == POOLING)..).unwrap_or_default()).err()
        };
        assert_eq!(opened(MOST), None, "{name}");
        assert_eq!(opened(MOST.saturating_add(1)), Some(setting(name, what)), "{name}");
    }
    let body = |length: usize| format!("{QWEN}{}", spaces(length.saturating_sub(config(QWEN).len())));
    assert_eq!(with(&body(MOST), &[]).err(), None);
    assert_eq!(with(&body(MOST.saturating_add(1)), &[]).err(), Some(setting("config.json", what)));
}

#[test]
fn a_refusal_repeats_no_more_than_a_piece_of_what_a_file_says() {
    let long = "w".repeat(100_000);
    let quoted = format!("\"{long}\"");
    let bodies = [
        format!("{QWEN}, \"model_type\": {quoted}"),
        format!("{QWEN}, \"hidden_act\": {quoted}"),
        format!("{QWEN}, \"hidden_size\": {quoted}"),
        format!("{QWEN}, \"rope_theta\": {quoted}"),
        format!("{QWEN}, \"rope_scaling\": {{\"type\": {quoted}}}"),
        format!("{}, \"classifier_pooling\": {quoted}", ranker()),
    ];
    let mut told: Vec<String> =
        bodies.iter().filter_map(|body| with(body, &[]).err()).map(|unfit| unfit.to_string()).collect();
    let extras = [
        (MODULES, format!("[{{\"type\": {quoted}}}]")),
        (POOLING, format!("{{\"pooling_mode\": {quoted}}}")),
        (POOLING, format!("{{\"pooling_mode_{long}\": true}}")),
        (POOLING, format!("{{\"pooling_mode\": \"mean\", \"embedding_dimension\": {quoted}}}")),
    ];
    for (name, text) in extras {
        let mean = (POOLING, "{\"pooling_mode\": \"mean\"}");
        let held = [mean, (name, text.as_str())];
        told.extend(
            bare(QWEN, held.get(usize::from(name == POOLING)..).unwrap_or_default())
                .err()
                .map(|unfit| unfit.to_string()),
        );
    }
    assert_eq!(told.len(), 10);
    for said in told {
        assert!(said.len() < MOST_SHOWN && said.contains("wwww") && said.contains("..."), "{said:.500}");
    }
}

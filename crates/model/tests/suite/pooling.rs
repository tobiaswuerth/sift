use sift_model::unfit::Unfit;

use crate::published::{MODERN, POOLING, QWEN, bare, config, ranker, with};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn stating(ways: &str) -> Option<Unfit> {
    let pooling = config(ways);
    let found = [QWEN, MODERN].map(|body| bare(body, &[(POOLING, pooling.as_str())]).err());
    let [qwen, modern] = found;
    assert_eq!(qwen, modern, "{ways}");
    qwen
}

#[test]
fn an_embedder_that_states_the_mean_alone_is_read() {
    let accepted = [
        "\"pooling_mode_mean_tokens\": true",
        "\"pooling_mode_mean_tokens\": true, \"pooling_mode_cls_token\": false, \"pooling_mode_lasttoken\": false",
        "\"pooling_mode\": \"mean\"",
        "\"pooling_mode\": \"mean\", \"pooling_mode_mean_tokens\": true, \"include_prompt\": true",
    ];
    for ways in accepted {
        assert_eq!(stating(ways), None, "{ways}");
    }
}

#[test]
fn an_embedder_that_pools_otherwise_is_refused_by_what_it_names() {
    let refused = [
        ("\"pooling_mode_cls_token\": true", "pooling_mode_cls_token"),
        ("\"pooling_mode_lasttoken\": true", "pooling_mode_lasttoken"),
        (
            "\"pooling_mode_mean_tokens\": true, \"pooling_mode_weightedmean_tokens\": true",
            "pooling_mode_weightedmean_tokens",
        ),
        (
            "\"pooling_mode_cls_token\": true, \"pooling_mode_lasttoken\": true",
            "pooling_mode_cls_token and pooling_mode_lasttoken",
        ),
        ("\"pooling_mode\": \"cls\"", "cls"),
        ("\"pooling_mode\": \"cls\", \"pooling_mode_mean_tokens\": true", "cls"),
        ("\"pooling_mode\": \"mean\", \"pooling_mode_max_tokens\": true", "pooling_mode_max_tokens"),
        ("\"pooling_mode\": \"max\", \"pooling_mode_cls_token\": true", "pooling_mode_cls_token and max"),
    ];
    for (ways, named) in refused {
        assert_eq!(stating(ways), Some(Unfit::Pooled(named.to_owned())), "{ways}");
    }
    assert_eq!(
        Unfit::Pooled(String::from("max")).to_string(),
        "the model pools its tokens by `max`, which cannot be written: use a model that pools by the mean"
    );
}

#[test]
fn an_embedder_that_does_not_say_how_it_pools_is_refused() {
    let silent = [
        "",
        "\"word_embedding_dimension\": 48",
        "\"pooling_mode_mean_tokens\": false, \"pooling_mode_cls_token\": false",
        "\"pooling_mode_mean_tokens\": \"true\"",
        "\"pooling_mode\": true",
    ];
    for ways in silent {
        assert_eq!(stating(ways), Some(Unfit::Unpooled), "{ways}");
    }
    assert_eq!(bare(QWEN, &[]).err(), Some(Unfit::Unpooled));
    let classified = format!("{MODERN}, \"classifier_pooling\": \"mean\"");
    assert_eq!(bare(&classified, &[]).err(), Some(Unfit::Unpooled));
    assert_eq!(
        Unfit::Unpooled.to_string(),
        "the model does not say how it pools its tokens: use a model that states the mean, in its \
         1_Pooling/config.json or as its `classifier_pooling`"
    );
}

#[test]
fn a_ranker_pools_as_its_config_says_whatever_a_pooling_file_holds() -> Tested {
    let first = "{\"pooling_mode_cls_token\": true}";
    assert!(bare(&ranker(), &[(POOLING, first)])?.recipe.ranks);
    let other = format!("{}, \"classifier_pooling\": \"cls\"", ranker());
    assert_eq!(with(&other, &[]).err(), Some(Unfit::Pooled(String::from("cls"))));
    let silent = ranker().replace("\"classifier_pooling\"", "\"unread\"");
    assert_eq!(with(&silent, &[]).err(), Some(Unfit::Unpooled));
    Ok(())
}

fn pooled_to(body: &str, stated: &str) -> Result<u32, Unfit> {
    let pooling = config(&format!("{stated}\"pooling_mode_mean_tokens\": true"));
    Ok(bare(body, &[(POOLING, pooling.as_str())])?.recipe.pooled)
}

#[test]
fn a_pooling_dimension_of_zero_or_none_falls_back_to_the_hidden_size() -> Tested {
    for (stated, pooled) in [("0", 48), ("-3", 48), ("\"many\"", 48), ("1", 1), ("768", 768), ("2048", 2048)] {
        assert_eq!(pooled_to(QWEN, &format!("\"word_embedding_dimension\": {stated}, "))?, pooled, "{stated}");
    }
    assert_eq!(pooled_to(QWEN, "")?, 48);
    assert_eq!(pooled_to(&ranker(), "\"word_embedding_dimension\": 2048, ")?, 2048);
    Ok(())
}

fn steps(types: &[&str]) -> String {
    let objects: Vec<String> = types.iter().map(|named| format!("{{\"type\": \"{named}\"}}")).collect();
    format!("[{}]", objects.join(", "))
}

#[test]
fn a_modules_file_may_list_a_transformer_a_pooling_and_a_normalizing_step() {
    let whole =
        steps(&["sentence_transformers.models.Transformer", "sentence_transformers.models.Pooling", "Normalize"]);
    let short = steps(&["a.Transformer", "a.Pooling"]);
    for modules in [whole.as_str(), short.as_str(), "[]", "{}"] {
        assert_eq!(with(QWEN, &[("modules.json", modules)]).err(), None, "{modules}");
    }
}

#[test]
fn a_step_that_cannot_be_run_is_refused_with_its_whole_type() {
    let cases = [
        (steps(&["sentence_transformers.models.Dense"]), "sentence_transformers.models.Dense"),
        (steps(&["a.Transformer", "a.Pooling", "Dense", "a.Normalize"]), "Dense"),
        (steps(&["a.Transformer", "a.Pooling", "st_quantize.FlexibleQuantizer"]), "st_quantize.FlexibleQuantizer"),
        (steps(&["a.Normalize.Other"]), "a.Normalize.Other"),
        (String::from("[{}]"), ""),
        (String::from("[{\"type\": 3}]"), ""),
        (String::from("[7]"), ""),
    ];
    for (modules, named) in cases {
        let found = with(QWEN, &[("modules.json", modules.as_str())]).err();
        assert_eq!(found, Some(Unfit::Module(named.to_owned())), "{modules}");
    }
    assert_eq!(
        Unfit::Module(String::from("a.Dense")).to_string(),
        "the model's modules.json names the step `a.Dense`, which cannot be run: use a model of a transformer, a \
         pooling and at most a normalizing step"
    );
}

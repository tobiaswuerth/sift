use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published::Published;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;

use crate::published::{MODERN, QWEN, config, ranker, with};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MINUTE: Duration = Duration::from_secs(60);

fn stored(files: &[(&str, &[u8])]) -> Result<(Memory, Arc<Still>), Failure> {
    let clock = Arc::new(Still::default());
    let shared: Arc<dyn Clock> = Arc::<Still>::clone(&clock);
    let memory = Memory::from(shared);
    for (name, bytes) in files {
        memory.write(&Path::new("m").join(name), bytes)?;
    }
    Ok((memory, clock))
}

fn open(files: &[(&str, &[u8])]) -> Result<Published, Unfit> {
    let (memory, clock) = stored(files)?;
    Published::open(&memory, Path::new("m"), Deadline::within(clock.as_ref(), MINUTE))
}

fn refusal(files: &[(&str, &[u8])]) -> Result<Unfit, Box<dyn std::error::Error>> {
    match open(files) {
        Err(unfit) => Ok(unfit),
        Ok(_) => Err("the folder was accepted".into()),
    }
}

fn complete(config: &str) -> Vec<(&str, &[u8])> {
    vec![("config.json", config.as_bytes()), ("tokenizer.json", b"{}")]
}

#[test]
fn a_missing_config_or_tokenizer_names_the_missing_file() -> Tested {
    let no_config = refusal(&[("tokenizer.json", b"{}")])?;
    assert_eq!(no_config, Unfit::Unreadable(Failure::Missing(Path::new("m").join("config.json"))));
    assert!(no_config.to_string().ends_with("config.json is missing"));
    let no_tokens = refusal(&[("config.json", config(QWEN).as_bytes())])?;
    assert_eq!(no_tokens, Unfit::Unreadable(Failure::Missing(Path::new("m").join("tokenizer.json"))));
    Ok(())
}

#[test]
fn a_config_that_is_not_json_says_so() -> Tested {
    for text in ["", "not json", "{\"model_type\": "] {
        let unfit = refusal(&complete(text))?;
        let Unfit::Config(what) = unfit else { return Err(format!("{text:?}: {unfit}").into()) };
        assert!(what.starts_with("is not JSON: "), "{text:?}: {what}");
        assert!(what.len() > "is not JSON: ".len(), "{text:?}: {what}");
    }
    let shown = refusal(&complete("x"))?.to_string();
    assert!(shown.starts_with("the model's config.json is not JSON: expected value at line 1 column 1"), "{shown}");
    assert!(shown.ends_with(": name a folder holding a whole model"), "{shown}");
    Ok(())
}

#[test]
fn a_model_of_another_kind_or_of_none_is_refused_by_its_name() -> Tested {
    let others = ["bert", "roberta", "xlm-roberta", "bidirectional_pplx_qwen3", "gpt2", "Qwen3", ""];
    for named in others {
        for body in [QWEN, MODERN] {
            let found = with(&format!("{body}, \"model_type\": \"{named}\""), &[]).err();
            assert_eq!(found, Some(Unfit::Family(named.to_owned())), "{named}");
        }
    }
    assert_eq!(refusal(&complete("{}"))?, Unfit::Family(String::new()));
    assert_eq!(refusal(&complete("{\"model_type\": 5}"))?, Unfit::Family(String::new()));
    assert_eq!(
        Unfit::Family(String::from("bert")).to_string(),
        "models of the kind `bert` cannot be run: use a qwen3 or modernbert model"
    );
    Ok(())
}

fn assert_configured(body: &str, what: &str) {
    assert_eq!(with(body, &[]).err(), Some(Unfit::Config(what.to_owned())), "{body}");
}

#[test]
fn each_missing_key_is_named() {
    let both = ["num_hidden_layers", "hidden_size", "num_attention_heads", "max_position_embeddings"];
    let cases = [
        (QWEN, [both.as_slice(), &["rope_theta", "rms_norm_eps"]].concat()),
        (MODERN, [both.as_slice(), &["norm_eps", "local_attention", "layer_types"]].concat()),
    ];
    for (body, keys) in cases {
        for key in keys {
            let what = format!("lacks `{key}`");
            assert_configured(&body.replace(&format!("\"{key}\""), "\"unread\""), &what);
            assert_configured(&format!("{body}, \"{key}\": {{}}"), &unusable(key, &what));
        }
    }
    for kind in ["full_attention", "sliding_attention"] {
        let unturned = MODERN.replace(&format!("\"{kind}\": {{\"rope_theta\""), &format!("\"{kind}\": {{\"unread\""));
        assert_configured(&unturned, &format!("lacks `rope_parameters.{kind}.rope_theta`"));
    }
    assert_eq!(
        Unfit::Config(String::from("lacks `hidden_size`")).to_string(),
        "the model's config.json lacks `hidden_size`: name a folder holding a whole model"
    );
}

fn unusable(key: &str, lacking: &str) -> String {
    if key.ends_with("norm_eps") {
        format!("has a `{key}` that is not a number a model can use")
    } else {
        lacking.to_owned()
    }
}

#[test]
fn the_older_spellings_of_a_modernbert_config_are_not_read() {
    let older = [
        ("\"norm_eps\"", "\"layer_norm_eps\"", "lacks `norm_eps`"),
        ("\"layer_types\"", "\"global_attn_every_n_layers\": 3, \"unread\"", "lacks `layer_types`"),
        (
            "\"rope_parameters\"",
            "\"global_rope_theta\": 160000, \"local_rope_theta\": 10000, \"unread\"",
            "lacks `rope_parameters.full_attention.rope_theta`",
        ),
    ];
    for (key, spelled, what) in older {
        assert_configured(&MODERN.replace(key, spelled), what);
    }
}

#[test]
fn a_number_is_read_from_one_up_to_its_bound_and_refused_outside_it() {
    let bounds = [
        (QWEN, "num_hidden_layers", 1024_u64),
        (QWEN, "hidden_size", 65_536),
        (QWEN, "num_attention_heads", 1024),
        (QWEN, "num_key_value_heads", 1024),
        (QWEN, "head_dim", 65_536),
        (QWEN, "max_position_embeddings", 4_294_967_295),
        (MODERN, "hidden_size", 65_536),
        (MODERN, "local_attention", 8192),
    ];
    for (body, key, most) in bounds {
        for within in [1, most] {
            assert_eq!(with(&format!("{body}, \"{key}\": {within}"), &[]).err(), None, "{key} {within}");
        }
        for outside in [0, most + 1, u64::MAX] {
            let what = format!("has a `{key}` of {outside}, where 1 to {most} can be run");
            assert_configured(&format!("{body}, \"{key}\": {outside}"), &what);
        }
    }
}

#[test]
fn a_qwen3_model_that_reads_in_one_direction_is_refused() {
    let unsaid = QWEN.replace("\"use_bidirectional_attention\"", "\"unread\"");
    assert_eq!(with(&unsaid, &[]).err(), Some(Unfit::Causal));
    for stated in ["false", "null", "\"true\"", "1"] {
        let found = with(&format!("{QWEN}, \"use_bidirectional_attention\": {stated}"), &[]).err();
        assert_eq!(found, Some(Unfit::Causal), "{stated}");
        let encoder = with(&format!("{MODERN}, \"use_bidirectional_attention\": {stated}"), &[]).err();
        assert_eq!(encoder, None, "{stated}");
    }
    assert_eq!(
        Unfit::Causal.to_string(),
        "the model reads its tokens in one direction only, which cannot be written: use a qwen3 model that sets \
         `use_bidirectional_attention`"
    );
}

#[test]
fn layer_types_name_every_layer_as_full_or_sliding() {
    let what = "has `layer_types` that do not name 3 layers of full or sliding attention";
    let odd = [
        "[]",
        "[\"full_attention\", \"full_attention\"]",
        "[\"full_attention\", \"full_attention\", \"full_attention\", \"full_attention\"]",
        "[\"full_attention\", \"linear_attention\", \"full_attention\"]",
        "[\"full_attention\", \"full_attention\", 7]",
    ];
    for listed in odd {
        assert_configured(&format!("{MODERN}, \"layer_types\": {listed}"), what);
    }
    assert_configured(&format!("{MODERN}, \"layer_types\": \"full_attention\""), "lacks `layer_types`");
}

#[test]
fn an_activation_other_than_the_one_sift_writes_is_refused_where_the_model_uses_it() {
    let said = |key: &str, written: &str| format!("has a `{key}` of \"relu\", where sift writes \"{written}\" alone");
    let relu = |body: &str, key: &str| format!("{body}, \"{key}\": \"relu\"");
    assert_configured(&relu(MODERN, "hidden_activation"), &said("hidden_activation", "gelu"));
    assert_configured(&relu(&ranker(), "classifier_activation"), &said("classifier_activation", "gelu"));
    assert_configured(&relu(QWEN, "hidden_act"), &said("hidden_act", "silu"));
    let numbered = "has a `hidden_act` of 5, where sift writes \"silu\" alone";
    assert_configured(&format!("{QWEN}, \"hidden_act\": 5"), numbered);
    let unsaid = ranker().replace("\"hidden_activation\"", "\"unread\"");
    let unsaid = unsaid.replace("\"classifier_activation\"", "\"unread\"");
    let silu = format!("{QWEN}, \"hidden_act\": \"silu\"");
    let accepted = [relu(MODERN, "classifier_activation"), relu(QWEN, "hidden_activation"), unsaid, silu];
    for body in accepted {
        assert_eq!(with(&body, &[]).err(), None, "{body}");
    }
}

#[test]
fn a_token_failure_shows_its_reason_and_a_late_read_is_unreadable() -> Tested {
    assert_eq!(Unfit::Tokens("bad".to_owned()).to_string(), "the model's tokenizer.json cannot be used: bad");
    let (memory, clock) = stored(&complete(&config(QWEN)))?;
    let deadline = Deadline::within(clock.as_ref(), MINUTE);
    clock.advance(MINUTE * 2);
    let late = Published::open(&memory, Path::new("m"), deadline).err();
    assert_eq!(late, Some(Unfit::Unreadable(Failure::Late(Path::new("m").join("config.json")))));
    Ok(())
}

#[test]
fn a_pooling_prompt_or_modules_file_that_is_not_json_is_refused_by_name() -> Tested {
    for name in ["1_Pooling/config.json", "config_sentence_transformers.json", "modules.json"] {
        let whole = config(QWEN);
        let mut files = complete(&whole);
        files.push((name, b"not json"));
        let unfit = refusal(&files)?;
        let Unfit::Extra { name: found, reason } = &unfit else { return Err(format!("{unfit}").into()) };
        assert_eq!(*found, name);
        assert!(reason.starts_with("expected"), "{reason}");
        let shown = format!("the model's {name} is not JSON ({reason}): name a folder holding a whole model");
        assert_eq!(unfit.to_string(), shown);
    }
    Ok(())
}

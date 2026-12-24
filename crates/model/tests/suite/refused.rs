use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_model::published::Published;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, refuse_a_read};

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
            assert_configured(&format!("{body}, \"{key}\": {{}}"), &unusable(key));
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

fn unusable(key: &str) -> String {
    let needed = match key {
        "rms_norm_eps" | "norm_eps" => return format!("has a `{key}` that is not a number a model can use"),
        "rope_theta" => "a number without quotes",
        "layer_types" => "a list",
        _ => "a whole number without quotes or a point",
    };
    format!("has a `{key}` of {{}}, where {needed} is needed")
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
        (QWEN, "max_position_embeddings", 4_294_967_295),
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
    let listless = "has a `layer_types` of \"full_attention\", where a list is needed";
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
    assert_configured(&format!("{MODERN}, \"layer_types\": \"full_attention\""), listless);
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

#[test]
fn a_settings_file_that_was_cut_to_nothing_is_refused_by_name_and_not_taken_for_a_missing_one() -> Tested {
    for name in ["1_Pooling/config.json", "config_sentence_transformers.json", "modules.json"] {
        let whole = config(QWEN);
        let mut files = complete(&whole);
        files.retain(|(kept, _)| *kept != name);
        files.push((name, b""));
        let reason = "EOF while parsing a value at line 1 column 0".to_owned();
        assert_eq!(refusal(&files)?, Unfit::Extra { name, reason });
    }
    Ok(())
}

#[test]
fn heads_are_counted_from_one_up_to_1024_whether_they_are_shared_or_not() {
    let counted = |heads: u64, shared: u64| {
        format!("{QWEN}, \"num_attention_heads\": {heads}, \"num_key_value_heads\": {shared}")
    };
    for (heads, shared) in [(1, 1), (1024, 1), (1024, 1024)] {
        assert_eq!(with(&counted(heads, shared), &[]).err(), None, "{heads} {shared}");
    }
    for (key, heads, shared) in [("num_attention_heads", 1025, 1), ("num_key_value_heads", 1024, 1025)] {
        assert_configured(&counted(heads, shared), &format!("has a `{key}` of 1025, where 1 to 1024 can be run"));
    }
    for (key, heads, shared) in [("num_attention_heads", 0, 1), ("num_key_value_heads", 1, 0)] {
        assert_configured(&counted(heads, shared), &format!("has a `{key}` of 0, where 1 to 1024 can be run"));
    }
}

#[test]
fn heads_that_cannot_share_their_keys_or_the_hidden_size_are_refused() {
    let unshared = format!("{QWEN}, \"num_key_value_heads\": 4");
    assert_configured(
        &unshared,
        "has a `num_attention_heads` of 6, which its `num_key_value_heads` of 4 does not divide",
    );
    let uneven = format!("{MODERN}, \"num_attention_heads\": 5");
    assert_configured(&uneven, "has a `hidden_size` of 32, which its `num_attention_heads` of 5 does not divide");
    assert_eq!(with(&format!("{QWEN}, \"hidden_size\": 50"), &[]).err(), None);
}

#[test]
fn a_head_holds_an_even_number_of_values_up_to_1024() {
    let refused =
        |width: u64| format!("has heads of {width} values each, where an even number from 2 to 1024 can be run");
    for width in [2_u64, 1024] {
        assert_eq!(with(&format!("{QWEN}, \"head_dim\": {width}"), &[]).err(), None, "{width}");
        let hidden = width.saturating_mul(4);
        assert_eq!(with(&format!("{MODERN}, \"hidden_size\": {hidden}"), &[]).err(), None, "{width}");
    }
    for width in [0, 1, 3, 1023, 1025, 1026, 65_536] {
        assert_configured(&format!("{QWEN}, \"head_dim\": {width}"), &refused(width));
    }
    for width in [1_u64, 3, 1026] {
        let hidden = width.saturating_mul(4);
        assert_configured(&format!("{MODERN}, \"hidden_size\": {hidden}"), &refused(width));
    }
}

#[test]
fn a_model_that_sets_biases_is_refused_where_its_family_would_use_them() {
    let ranker = ranker();
    let used = [
        (QWEN, "attention_bias"),
        (MODERN, "attention_bias"),
        (MODERN, "mlp_bias"),
        (MODERN, "norm_bias"),
        (ranker.as_str(), "norm_bias"),
        (ranker.as_str(), "classifier_bias"),
    ];
    for (body, key) in used {
        for set in ["true", "1"] {
            let said = format!("sets `{key}`, where sift writes a model without such biases alone");
            assert_configured(&format!("{body}, \"{key}\": {set}"), &said);
        }
        for unset in ["false", "null"] {
            assert_eq!(with(&format!("{body}, \"{key}\": {unset}"), &[]).err(), None, "{key} {unset}");
        }
    }
    assert_eq!(with(&format!("{MODERN}, \"classifier_bias\": true"), &[]).err(), None);
}

#[test]
fn a_tokenizer_of_64_mib_is_read_and_a_larger_one_refused_before_it_is() -> Tested {
    const MOST: usize = 64 << 20;
    let whole = config(&format!("{QWEN}, \"unread\": 0"));
    let mean = ("1_Pooling/config.json", b"{\"pooling_mode\": \"mean\"}".as_slice());
    let mut bytes = vec![b' '; MOST];
    let held = open(&[("config.json", whole.as_bytes()), ("tokenizer.json", &bytes), mean])?;
    assert_eq!(held.tokenizer.len(), MOST);
    bytes.push(b' ');
    let (memory, clock) = stored(&[("config.json", whole.as_bytes()), ("tokenizer.json", &bytes), mean])?;
    refuse_a_read(&memory.faults, "tokenizer.json");
    let found = Published::open(&memory, Path::new("m"), Deadline::within(clock.as_ref(), MINUTE)).err();
    let larger = Unfit::Setting { name: "tokenizer.json", what: String::from("is larger than 64 MiB") };
    assert_eq!(found, Some(larger));
    Ok(())
}

#[test]
fn a_settings_file_that_cannot_be_read_is_told_and_not_taken_for_a_missing_one() -> Tested {
    let whole = config(QWEN);
    for name in ["1_Pooling/config.json", "config_sentence_transformers.json", "modules.json", "tokenizer_config.json"]
    {
        let mut files = complete(&whole);
        files.retain(|(kept, _)| *kept != name);
        files.push((name, b"{}"));
        let (memory, clock) = stored(&files)?;
        refuse_a_read(&memory.faults, name);
        let found = Published::open(&memory, Path::new("m"), Deadline::within(clock.as_ref(), MINUTE)).err();
        let reason = "the fake files refused this read".to_owned();
        let refused = Failure::Refused { path: Path::new("m").join(name), reason };
        assert_eq!(found, Some(Unfit::Unreadable(refused)), "{name}");
    }
    Ok(())
}

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::published::Published;
use sift_model::unfit::Unfit;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::seeded::Seeded;

type Tested = Result<(), Box<dyn std::error::Error>>;

const CONFIG: &str =
    "{\"model_type\": \"qwen3\", \"num_hidden_layers\": 2, \"hidden_size\": 16, \"num_attention_heads\": 4}";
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
    let no_tokens = refusal(&[("config.json", CONFIG.as_bytes())])?;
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
fn an_unknown_or_absent_model_type_is_unfit_and_names_the_kinds_that_run() -> Tested {
    let unknown = refusal(&complete("{\"model_type\": \"gpt2\", \"num_hidden_layers\": 1}"))?;
    assert_eq!(unknown, Unfit::Family("gpt2".to_owned()));
    let shown = unknown.to_string();
    assert!(shown.contains("`gpt2`") && shown.contains("qwen3, modernbert, bert or xlm-roberta"), "{shown}");
    assert_eq!(refusal(&complete("{}"))?, Unfit::Family(String::new()));
    assert_eq!(refusal(&complete("{\"model_type\": 5}"))?, Unfit::Family(String::new()));
    Ok(())
}

#[test]
fn each_missing_key_is_named() -> Tested {
    let keys = ["num_hidden_layers", "hidden_size", "num_attention_heads"];
    for left_out in keys {
        let kept: Vec<String> =
            keys.iter().filter(|key| **key != left_out).map(|key| format!("\"{key}\": 2")).collect();
        let config = format!("{{\"model_type\": \"qwen3\", {}}}", kept.join(", "));
        let unfit = refusal(&complete(&config))?;
        assert_eq!(unfit, Unfit::Config(format!("lacks `{left_out}`")));
        assert_eq!(
            unfit.to_string(),
            format!("the model's config.json lacks `{left_out}`: name a folder holding a whole model")
        );
    }
    let text = refusal(&complete("{\"model_type\": \"qwen3\", \"num_hidden_layers\": \"2\"}"))?;
    assert_eq!(text, Unfit::Config("lacks `num_hidden_layers`".to_owned()));
    Ok(())
}

#[test]
fn a_token_failure_shows_its_reason_and_a_late_read_is_unreadable() -> Tested {
    assert_eq!(Unfit::Tokens("bad".to_owned()).to_string(), "the model's tokenizer.json cannot be used: bad");
    let (memory, clock) = stored(&complete(CONFIG))?;
    let deadline = Deadline::within(clock.as_ref(), MINUTE);
    clock.advance(MINUTE * 2);
    let late = Published::open(&memory, Path::new("m"), deadline).err();
    assert_eq!(late, Some(Unfit::Unreadable(Failure::Late(Path::new("m").join("config.json")))));
    Ok(())
}

#[test]
fn the_front_changes_when_any_of_its_files_changes() -> Tested {
    let prompts: &[u8] = b"{\"prompts\": {\"query\": \"Q\"}}";
    let pooling: &[u8] = b"{\"pooling_mode_lasttoken\": true}";
    let build = |config: &str, lasting: &[u8], prompted: &[u8], tokens: &[u8]| {
        open(&[
            ("config.json", config.as_bytes()),
            ("1_Pooling/config.json", lasting),
            ("config_sentence_transformers.json", prompted),
            ("tokenizer.json", tokens),
        ])
        .map(|package| package.front)
    };
    let base = build(CONFIG, pooling, prompts, b"{}")?;
    assert_eq!(base, build(CONFIG, pooling, prompts, b"{}")?);
    let changed = [
        build(&CONFIG.replace("16", "17"), pooling, prompts, b"{}")?,
        build(CONFIG, b"{\"pooling_mode_lasttoken\": false}", prompts, b"{}")?,
        build(CONFIG, pooling, b"{\"prompts\": {\"query\": \"R\"}}", b"{}")?,
        build(CONFIG, pooling, prompts, b"{ }")?,
    ];
    let distinct: BTreeSet<ContentHash> = changed.iter().copied().chain([base]).collect();
    assert_eq!(distinct.len(), 5);
    let absent = open(&complete(CONFIG))?.front;
    assert_eq!(absent, build(CONFIG, b"", b"", b"{}")?);
    Ok(())
}

const PIECE: usize = 32 << 20;

fn assert_weighed_whole(size: usize) -> Tested {
    let mut seeded = Seeded::new(21);
    let block = seeded.bytes(1 << 20);
    let mut whole = block.repeat(size.div_ceil(block.len()));
    whole.truncate(size);
    for (number, chunk) in whole.chunks_mut(block.len()).enumerate() {
        if let Some(first) = chunk.first_mut() {
            *first = u8::try_from(number & 0xff)?;
        }
    }
    let mut files = complete(CONFIG);
    files.push(("model.safetensors", &whole));
    let (memory, clock) = stored(&files)?;
    let deadline = Deadline::within(clock.as_ref(), MINUTE);
    let package = Published::open(&memory, Path::new("m"), deadline)?;
    assert_eq!(package.weighed(&memory, deadline)?, ContentHash::of(&whole), "size {size}");
    assert_eq!(memory.faults.reads(), u64::try_from(size.div_ceil(PIECE))?.saturating_add(2), "size {size}");
    Ok(())
}

#[test]
fn small_weights_are_hashed_like_the_whole_file() -> Tested {
    for size in [0, 1, 999, (1 << 20) + 3] {
        assert_weighed_whole(size)?;
    }
    Ok(())
}

#[test]
fn weights_of_exactly_one_piece_are_hashed_like_the_whole_file() -> Tested {
    assert_weighed_whole(PIECE)
}

#[test]
fn weights_larger_than_one_piece_are_hashed_in_pieces_like_the_whole_file() -> Tested {
    assert_weighed_whole(PIECE + 1)
}

#[test]
fn weights_of_exactly_two_pieces_are_hashed_like_the_whole_file() -> Tested {
    assert_weighed_whole(2 * PIECE)
}
#[test]
fn missing_weights_are_unreadable() -> Tested {
    let (memory, clock) = stored(&complete(CONFIG))?;
    let deadline = Deadline::within(clock.as_ref(), MINUTE);
    let package = Published::open(&memory, Path::new("m"), deadline)?;
    let missing = package.weighed(&memory, deadline).err();
    assert_eq!(missing, Some(Unfit::Unreadable(Failure::Missing(Path::new("m").join("model.safetensors")))));
    Ok(())
}

#[test]
fn a_pooling_or_prompt_file_that_is_not_json_is_refused_by_name() -> Tested {
    for name in ["1_Pooling/config.json", "config_sentence_transformers.json"] {
        let mut files = complete(CONFIG);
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

fn with_modules(modules: &str) -> Vec<(&str, &[u8])> {
    let mut files = complete(CONFIG);
    files.push(("modules.json", modules.as_bytes()));
    files
}

#[test]
fn a_step_that_cannot_be_run_is_refused_with_its_whole_type_and_a_message_naming_it() -> Tested {
    let named = "sentence_transformers.models.Dense";
    let unfit = refusal(&with_modules(&format!("[{{\"type\": \"{named}\"}}]")))?;
    assert_eq!(unfit, Unfit::Module(named.to_owned()));
    let shown = "the model's modules.json names the step `sentence_transformers.models.Dense`, which cannot be run: \
                 use a model of a transformer, a pooling and at most a normalizing step";
    assert_eq!(unfit.to_string(), shown);
    let later = "[{\"type\": \"a.Transformer\"}, {\"type\": \"a.Pooling\"}, {\"type\": \"Dense\"}, {\"type\": \"a.Normalize\"}]";
    assert_eq!(refusal(&with_modules(later))?, Unfit::Module("Dense".to_owned()));
    Ok(())
}

#[test]
fn a_step_without_a_type_string_is_refused_as_an_empty_name() -> Tested {
    for modules in ["[{}]", "[{\"type\": 3}]", "[7]"] {
        assert_eq!(refusal(&with_modules(modules))?, Unfit::Module(String::new()), "{modules}");
    }
    Ok(())
}

#[test]
fn a_modules_file_that_is_not_json_is_refused_by_name() -> Tested {
    let unfit = refusal(&with_modules("not json"))?;
    assert!(matches!(&unfit, Unfit::Extra { name: "modules.json", .. }), "{unfit}");
    assert!(unfit.to_string().starts_with("the model's modules.json is not JSON"));
    Ok(())
}

#[test]
fn the_front_changes_when_a_modules_file_is_added_or_changed() -> Tested {
    let none = open(&complete(CONFIG))?.front;
    let empty = open(&with_modules("[]"))?.front;
    let transformer = open(&with_modules("[{\"type\": \"a.Transformer\"}]"))?.front;
    let distinct: BTreeSet<ContentHash> = [none, empty, transformer].into_iter().collect();
    assert_eq!(distinct.len(), 3);
    assert_eq!(transformer, open(&with_modules("[{\"type\": \"a.Transformer\"}]"))?.front);
    Ok(())
}

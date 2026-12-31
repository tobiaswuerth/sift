use std::fs;

use serde_json::json;
use sift_testkit::tiny::{TinyModel, packaged};

use crate::rig::{
    Sandbox, Tested, at, configure_runtime, hits, json, led, refused, sandbox, set_package, sift, text, worker,
};

pub(crate) fn modelled() -> Result<(Sandbox, String), Box<dyn std::error::Error>> {
    worker()?;
    let kit = sandbox()?;
    let model = packaged(&kit.root, TinyModel::Qwen3)?;
    configure_runtime(&kit.home)?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    Ok((kit, text(&model)))
}

fn status_of(kit: &Sandbox, key: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    Ok(at(&json(&sift(&kit.home, &["status"])?)?, key))
}

#[test]
fn a_model_named_in_the_settings_is_held_from_the_next_call_on_and_none_leaves_it_out() -> Tested {
    let (kit, model) = modelled()?;
    assert_eq!(status_of(&kit, "/model")?, json!("none"));
    set_package(&kit.home, "model", &model)?;
    assert_eq!(status_of(&kit, "/model")?, json!("not loaded"));
    set_package(&kit.home, "model", "none")?;
    assert_eq!(status_of(&kit, "/model")?, json!("none"));
    Ok(())
}

fn misnamed(kit: &Sandbox, section: &str, why: &str) -> String {
    let file = text(&kit.home.join("sift.toml"));
    let advice = format!("write another folder there, or take the line out and run `{} setup`", led(&kit.home));
    format!("the line `package` under `[{section}]` in {file}: {why}; {advice}")
}

#[test]
fn a_folder_that_is_no_model_is_told_at_the_next_call_with_the_line_to_mend_and_words_are_still_found() -> Tested {
    let (kit, _) = modelled()?;
    let empty = kit.root.join("empty");
    fs::create_dir_all(&empty)?;
    set_package(&kit.home, "model", &text(&empty))?;
    let why = format!(
        "`{}` holds no model package, as its package.json is missing: name the folder that `sift-model pack` wrote",
        text(&empty)
    );
    let said = misnamed(&kit, "model", &why).replace(&led(&kit.home), "sift");
    let synced = sift(&kit.home, &["sync"])?;
    let report: serde_json::Value = serde_json::from_slice(&synced.stdout)?;
    assert_eq!(synced.status.code(), Some(1), "{report}");
    assert_eq!(at(&report, "/synced/0/fault"), json!(format!("meaning: {said}")));
    assert_eq!(status_of(&kit, "/model")?, json!(said));
    let found = json(&sift(&kit.home, &["search", "willow"])?)?;
    assert!(hits(&found).iter().any(|at| at.starts_with("notes/valley.md")), "{found}");
    Ok(())
}

#[test]
fn a_model_of_the_other_kind_is_told_with_the_line_that_names_it_and_the_section_it_belongs_to() -> Tested {
    let (kit, model) = modelled()?;
    worker()?;
    let ranker = text(&packaged(&kit.root, TinyModel::Ranker)?);
    let cases = [
        ("model", ranker, "this model ranks and does not encode: it belongs under `[ranker]`"),
        ("ranker", model, "this model encodes and does not rank: it belongs under `[model]`"),
    ];
    for (section, folder, why) in cases {
        set_package(&kit.home, section, &folder)?;
        let said = misnamed(&kit, section, why).replace(&led(&kit.home), "sift");
        assert_eq!(status_of(&kit, &format!("/{section}"))?, json!(said));
    }
    Ok(())
}

#[test]
fn a_word_that_names_no_agent_is_refused_with_how_it_is_written_and_no_token_is_shown() -> Tested {
    let kit = sandbox()?;
    let agent = |word: &str| -> Result<String, std::io::Error> {
        let (code, said) = refused(&sift(&kit.home, &["setup", "--agent", word])?);
        assert_eq!(code, Some(1), "{said}");
        Ok(said)
    };
    assert_eq!(agent("nowhere")?, "sift: `redacted` names no agent: write it as token@host:port");
    assert_eq!(agent("secret@nowhere")?, "sift: `nowhere` is no address: write HOST:PORT, as 127.0.0.1:7461");
    let portless = agent("secret@localhost:0")?;
    assert!(portless.starts_with("sift: `localhost:0` names the port 0, at which nobody answers: "), "{portless}");
    assert!(!kit.home.exists());
    Ok(())
}

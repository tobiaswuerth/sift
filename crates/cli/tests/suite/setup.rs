use std::fs;
use std::path::Path;
use std::process::Output;

use serde_json::{Value, json};

use crate::meaning::modelled;
use crate::rig::{Sandbox, Tested, at, refused, sandbox, sift, text};

pub(crate) fn lines(output: &Output) -> Result<Vec<Value>, serde_json::Error> {
    String::from_utf8_lossy(&output.stdout).lines().map(serde_json::from_str).collect()
}

pub(crate) fn worded(kit: &Sandbox) -> Result<(), std::io::Error> {
    fs::create_dir_all(&kit.home)?;
    let own = kit.root.join("onnxruntime.dll");
    let settings = format!(
        "[runtime]\nlibrary = '{}'\n\n[model]\npackage = \"none\"\n\n[ranker]\npackage = \"none\"\n",
        text(&own)
    );
    fs::write(kit.home.join("sift.toml"), settings)
}

fn settings(home: &Path) -> Result<String, std::io::Error> {
    fs::read_to_string(home.join("sift.toml"))
}

#[test]
fn a_new_home_without_a_terminal_is_refused_with_the_flags_that_answer_and_nothing_is_made() -> Tested {
    let kit = sandbox()?;
    let said = "sift: nobody is here to ask, and nothing was changed: say what runs the models with --device gpu, \
                --device cpu or --worker TOKEN@HOST:PORT, or take what fits this machine with --defaults";
    assert_eq!(refused(&sift(&kit.home, &["setup"])?), (Some(1), said.to_owned()));
    assert!(!kit.home.exists());
    Ok(())
}

#[test]
fn a_home_of_words_alone_is_set_up_without_a_download_and_a_second_run_changes_nothing() -> Tested {
    let kit = sandbox()?;
    worded(&kit)?;
    let home = text(&kit.home);
    let next = format!("sift --home \"{home}\" add NAME FOLDER");
    let told = |state: &str| {
        [
            json!({"step": "home", "folder": home, "state": "kept"}),
            json!({"step": "route", "route": "cpu", "state": state}),
            json!({"step": "model", "package": null, "state": "kept"}),
            json!({"step": "ranker", "package": null, "state": "kept"}),
            json!({"step": "ready", "ready": true, "missing": [], "next": next}),
        ]
    };
    let first = sift(&kit.home, &["setup", "--device", "cpu"])?;
    assert_eq!((lines(&first)?, first.status.code()), (told("set").to_vec(), Some(0)));
    let before = settings(&kit.home)?;
    for words in [["setup"].as_slice(), &["setup", "--device", "cpu"], &["setup", "--defaults"], &["setup", "--check"]]
    {
        let again = sift(&kit.home, words)?;
        assert_eq!((lines(&again)?, again.status.code()), (told("kept").to_vec(), Some(0)), "{words:?}");
    }
    assert_eq!(settings(&kit.home)?, before);
    Ok(())
}

#[test]
fn a_check_of_a_new_home_names_what_every_machine_needs_and_makes_nothing() -> Tested {
    let kit = sandbox()?;
    let output = sift(&kit.home, &["setup", "--device", "cpu", "--check"])?;
    let told = lines(&output)?;
    let missing = json!(["ONNX Runtime", "voyage-4-nano", "multilingual-reranker-base"]);
    let last = json!({"step": "ready", "ready": false, "missing": missing, "next": null});
    assert_eq!((told.last(), output.status.code()), (Some(&last), Some(1)));
    assert!(!kit.home.exists());
    Ok(())
}

#[test]
fn a_check_with_the_defaults_asks_this_machine_for_its_gpu_and_makes_nothing() -> Tested {
    let kit = sandbox()?;
    let output = sift(&kit.home, &["setup", "--defaults", "--check"])?;
    let last = lines(&output)?.pop().ok_or("a last line")?;
    assert_eq!((at(&last, "/missing/0"), output.status.code()), (json!("ONNX Runtime"), Some(1)));
    assert!(!kit.home.exists());
    Ok(())
}

#[test]
fn a_machine_that_trusts_no_server_is_told_so_for_each_thing_to_fetch_and_no_test_can_download() -> Tested {
    let kit = sandbox()?;
    let output = sift(&kit.home, &["setup", "--device", "cpu"])?;
    let told = lines(&output)?;
    let failed = told.iter().filter(|line| at(line, "/state") == json!("failed"));
    let whys: Vec<Value> = failed.map(|line| at(line, "/why")).collect();
    assert_eq!((whys.len(), output.status.code()), (3, Some(1)), "{told:?}");
    let advised = |why: &Value| why.as_str().is_some_and(|why| why.contains("give this machine trusted certificates"));
    assert!(whys.iter().all(advised), "{whys:?}");
    assert!(!kit.home.join("packages").exists() && !kit.home.join("runtimes").exists());
    Ok(())
}

#[test]
fn a_model_of_ones_own_is_kept_and_started_and_nothing_is_brought() -> Tested {
    let (kit, model) = modelled()?;
    sift(&kit.home, &["model", &model])?;
    fs::write(kit.home.join("sift.toml"), format!("{}\n[ranker]\npackage = \"none\"\n", settings(&kit.home)?))?;
    let output = sift(&kit.home, &["setup", "--device", "cpu"])?;
    let mut said = lines(&output)?;
    let start = said.iter_mut().find(|line| at(line, "/step") == json!("start")).and_then(Value::as_object_mut);
    let took = start.and_then(|start| start.remove("elapsed_ms")).ok_or("the time of the start")?;
    assert!(took.is_u64(), "{took}");
    let next = format!("sift --home \"{}\" sync", text(&kit.home));
    let told = [
        json!({"step": "home", "folder": text(&kit.home), "state": "kept"}),
        json!({"step": "route", "route": "cpu", "state": "set"}),
        json!({"step": "model", "package": model, "state": "kept"}),
        json!({"step": "ranker", "package": null, "state": "kept"}),
        json!({"step": "start", "package": model, "device": "cpu (threads: 2)", "state": "done"}),
        json!({"step": "ready", "ready": true, "missing": [], "next": next}),
    ];
    assert_eq!((said, output.status.code()), (told.to_vec(), Some(0)));
    Ok(())
}

#[test]
fn a_flag_that_setup_no_longer_has_is_refused() -> Tested {
    let kit = sandbox()?;
    for flag in ["--collection", "--route", "--model", "--ranker", "--accept", "--show-licence"] {
        let (code, said) = refused(&sift(&kit.home, &["setup", flag, "any"])?);
        assert_eq!(code, Some(2), "{said}");
        assert!(said.starts_with(&format!("error: unexpected argument '{flag}' found")), "{said}");
    }
    assert!(!kit.home.exists());
    Ok(())
}

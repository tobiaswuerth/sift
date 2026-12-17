mod common;

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};
use sift_testkit::tiny::{Kind, Pooled, write};
use tempfile::TempDir;

use crate::common::{binary, shown, sift};

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Fixture {
    _folder: TempDir,
    store: PathBuf,
    source: String,
    model: String,
}

struct Listening(Child);

impl Drop for Listening {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let folder = tempfile::tempdir()?;
    let source = folder.path().join("notes");
    fs::create_dir_all(&source)?;
    fs::write(source.join("harbor.md"), "# Harbor\n\namber basalt cedar delta ember fjord.\n")?;
    fs::write(source.join("valley.md"), "# Valley\n\nwillow yarrow zephyr anchor beacon canyon.\n")?;
    let model = folder.path().join("model");
    write(&model, Kind::Qwen3, Pooled::Last)?;
    Ok(Fixture {
        store: folder.path().join("store"),
        source: source.to_string_lossy().into_owned(),
        model: model.to_string_lossy().into_owned(),
        _folder: folder,
    })
}

fn hits(found: &std::process::Output) -> Result<Vec<String>, serde_json::Error> {
    let all = shown(found, &["/hits"])?;
    let listed = all.first().and_then(Value::as_array).cloned().unwrap_or_default();
    Ok(listed.iter().filter_map(|hit| hit.get("at").and_then(Value::as_str)).map(str::to_owned).collect())
}

fn synced(kit: &Fixture, toolkit: Option<&Path>) -> Result<std::process::Output, std::io::Error> {
    let mut command = Command::new(binary());
    command.arg("--store").arg(&kit.store).args(["--model", &kit.model, "sync", &kit.source]);
    match toolkit {
        Some(folder) => command.env("CUDA_PATH", folder),
        None => command.env_remove("CUDA_PATH"),
    };
    command.output()
}

fn said(store: &Path, arguments: &[&str]) -> Result<(Option<i32>, String), std::io::Error> {
    let output = sift(store, arguments)?;
    Ok((output.status.code(), String::from_utf8_lossy(&output.stderr).trim().to_owned()))
}

fn listening(token: &str, model: &str) -> Result<(Listening, String), Box<dyn std::error::Error>> {
    let worker = binary().with_file_name(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    let mut command = Command::new(worker);
    command.args(["--package", model, "--listen", "127.0.0.1:0", "--token", token]);
    let mut child = command.stderr(Stdio::piped()).stdin(Stdio::null()).stdout(Stdio::null()).spawn()?;
    let stderr = child.stderr.take().ok_or("stderr")?;
    let guard = Listening(child);
    let mut line = String::new();
    BufReader::new(stderr).read_line(&mut line)?;
    let address = line.split("answering on ").nth(1).and_then(|rest| rest.split(' ').next());
    Ok((guard, address.ok_or("the announced address")?.to_owned()))
}

#[test]
fn a_sync_with_a_model_encodes_every_passage_and_status_counts_them() -> Tested {
    let kit = fixture()?;
    let synced = sift(&kit.store, &["--model", &kit.model, "sync", &kit.source])?;
    assert_eq!(synced.status.code(), Some(0), "{}", String::from_utf8_lossy(&synced.stderr));
    let seen = shown(&synced, &["/passages", "/meaning/encoded", "/meaning/failed", "/meaning/stages/0"])?;
    assert_eq!(seen.first(), seen.get(1));
    assert!(seen.first().and_then(Value::as_u64).is_some_and(|passages| passages >= 2));
    assert_eq!(seen.get(2), Some(&Value::Null));
    assert!(seen.get(3).is_some_and(Value::is_object));
    let status = sift(&kit.store, &["status"])?;
    let counts = shown(&status, &["/passages", "/encoded_passages", "/encoder"])?;
    assert_eq!(counts.first(), seen.first());
    assert_eq!(counts.first(), counts.get(1));
    assert!(counts.get(2).and_then(Value::as_str).is_some_and(|encoder| !encoder.is_empty()));
    Ok(())
}

#[test]
fn a_sync_without_a_model_encodes_nothing_and_a_later_sync_with_one_catches_up() -> Tested {
    let kit = fixture()?;
    let plain = sift(&kit.store, &["sync", &kit.source])?;
    assert_eq!(shown(&plain, &["/meaning"])?, [Value::Null]);
    let before = shown(&sift(&kit.store, &["status"])?, &["/passages", "/encoded_passages", "/encoder"])?;
    assert_eq!(before.get(1), Some(&json!(0)));
    assert_eq!(before.get(2), Some(&Value::Null));
    let caught = sift(&kit.store, &["--model", &kit.model, "sync", &kit.source])?;
    assert_eq!(caught.status.code(), Some(0));
    assert_eq!(
        shown(&caught, &["/added", "/meaning/encoded"])?,
        [json!(0), before.first().cloned().unwrap_or_default()]
    );
    let after = shown(&sift(&kit.store, &["status"])?, &["/passages", "/encoded_passages"])?;
    assert_eq!(after.first(), before.first());
    assert_eq!(after.first(), after.get(1));
    Ok(())
}

#[test]
fn a_search_with_the_model_answers_and_without_it_answers_by_words_with_a_note() -> Tested {
    let kit = fixture()?;
    sift(&kit.store, &["--model", &kit.model, "sync", &kit.source])?;
    let meant = sift(&kit.store, &["--model", &kit.model, "search", "basalt cedar", "--size", "1000"])?;
    assert_eq!(meant.status.code(), Some(0), "{}", String::from_utf8_lossy(&meant.stderr));
    assert_eq!(shown(&meant, &["/partial"])?, [Value::Null]);
    assert!(hits(&meant)?.iter().any(|at| at.starts_with("harbor.md")), "{:?}", hits(&meant)?);
    let words = sift(&kit.store, &["search", "basalt cedar", "--size", "1000"])?;
    assert_eq!(words.status.code(), Some(0));
    assert!(hits(&words)?.iter().any(|at| at.starts_with("harbor.md")));
    let note = shown(&words, &["/partial"])?;
    assert!(note.first().and_then(Value::as_str).is_some_and(|note| note.contains("is not running")), "{note:?}");
    Ok(())
}

#[test]
fn a_worker_without_an_at_sign_or_a_model_folder_that_does_not_exist_is_refused() -> Tested {
    let kit = fixture()?;
    let form = said(&kit.store, &["--model", &kit.model, "--worker", "nonsense", "search", "amber"])?;
    assert_eq!(form, (Some(1), "sift: write the worker as token@host:port".to_owned()));
    let absent = kit.store.with_file_name("absent-model").to_string_lossy().into_owned();
    let missing = said(&kit.store, &["--model", &absent, "search", "amber"])?;
    assert_eq!(missing.0, Some(1));
    assert!(missing.1.starts_with("sift: ") && missing.1.contains("config.json is missing"), "{}", missing.1);
    let unsynced = said(&kit.store, &["--model", &absent, "sync", &kit.source])?;
    assert_eq!(unsynced.0, Some(1));
    Ok(())
}

#[test]
fn a_remote_worker_encodes_and_answers_and_a_wrong_token_is_refused() -> Tested {
    let kit = fixture()?;
    let (_worker, address) = listening("s3cret", &kit.model)?;
    let remote = format!("s3cret@{address}");
    let synced = sift(&kit.store, &["--model", &kit.model, "--worker", &remote, "sync", &kit.source])?;
    assert_eq!(synced.status.code(), Some(0), "{}", String::from_utf8_lossy(&synced.stderr));
    let seen = shown(&synced, &["/passages", "/meaning/encoded", "/meaning/failed"])?;
    assert_eq!((seen.first(), seen.get(2)), (seen.get(1), Some(&Value::Null)));
    let found = sift(&kit.store, &["--model", &kit.model, "--worker", &remote, "search", "willow yarrow"])?;
    assert_eq!(shown(&found, &["/partial"])?, [Value::Null]);
    assert!(hits(&found)?.iter().any(|at| at.starts_with("valley.md")));
    let wrong = format!("other@{address}");
    let refused = said(&kit.store, &["--model", &kit.model, "--worker", &wrong, "search", "willow"])?;
    assert_eq!(refused.0, Some(1));
    assert!(refused.1.contains("wrong token"), "{}", refused.1);
    Ok(())
}

#[test]
fn the_worker_starts_whether_or_not_a_cuda_toolkit_is_named() -> Tested {
    for toolkit in [None, Some(Path::new("no-such-toolkit"))] {
        let kit = fixture()?;
        let synced = synced(&kit, toolkit)?;
        assert_eq!(synced.status.code(), Some(0), "{toolkit:?}: {}", String::from_utf8_lossy(&synced.stderr));
        let encoded = shown(&synced, &["/meaning/encoded"])?;
        assert!(encoded.first().and_then(Value::as_u64).is_some_and(|count| count >= 2), "{toolkit:?}");
    }
    Ok(())
}

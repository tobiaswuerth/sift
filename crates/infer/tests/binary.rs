mod common;

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_encode::worker::Worker;
use sift_encode::{Encoder, Urgency};
use sift_proto::message::{Call, Message, VERSION};
use sift_proto::stream::{receive, send};
use sift_testkit::seeded::Seeded;
use sift_testkit::tiny::{Kind, Pooled, WIDE};

use crate::common::{WIDTH, apart, model, row};

type Tested = Result<(), Box<dyn std::error::Error>>;

struct Ran {
    code: Option<i32>,
    messages: Vec<Message>,
    errors: String,
}

fn run(folder: &Path, extra: &[&str], input: &[Message]) -> Result<Ran, Box<dyn std::error::Error>> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--package").arg(folder).args(extra);
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut wire = Vec::new();
    for message in input {
        send(&mut wire, message)?;
    }
    child.stdin.take().ok_or("stdin")?.write_all(&wire)?;
    let output = child.wait_with_output()?;
    let mut from = output.stdout.as_slice();
    let mut messages = Vec::new();
    while let Some(message) = receive(&mut from)? {
        messages.push(message);
    }
    Ok(Ran { code: output.status.code(), messages, errors: String::from_utf8_lossy(&output.stderr).into_owned() })
}

fn hello(token: &str) -> Message {
    Message::Hello { version: VERSION, token: token.to_owned() }
}

#[test]
fn the_worker_greets_encodes_and_ends_on_bye_over_stdin_and_stdout() -> Tested {
    let (folder, package, loaded) = model(Kind::Qwen3, Pooled::Last)?;
    let rows = vec![row(&mut Seeded::new(12), 5)?, row(&mut Seeded::new(13), 2)?];
    let call = Call { id: 8, urgent: false, budget_ms: 0 };
    let session = [hello(""), Message::Encode { call, rows: rows.clone() }, Message::Bye];
    let ran = run(folder.path(), &[], &session)?;
    assert_eq!((ran.code, ran.errors.as_str()), (Some(0), ""));
    assert_eq!(ran.messages.len(), 2);
    let Some(Message::Ready(ready)) = ran.messages.first() else { return Err("ready".into()) };
    let stored = fs::read(package.weights())?;
    assert_eq!((ready.front, ready.weights), (package.front, ContentHash::of(&stored)));
    assert_eq!((usize::try_from(ready.width)?, ready.ranks, ready.device.as_str()), (WIDTH, false, "cpu"));
    let Some(Message::Vectors { id, width, values }) = ran.messages.get(1) else { return Err("vectors".into()) };
    assert_eq!((*id, usize::try_from(*width)?), (8, WIDTH));
    assert!(apart(values, &loaded.embed(&rows)?) < 1e-5);
    Ok(())
}

#[test]
fn the_worker_of_a_wide_model_reports_and_sends_the_width_it_keeps() -> Tested {
    let (folder, _package, loaded) = model(Kind::Qwen3Wide, Pooled::Last)?;
    let rows = vec![row(&mut Seeded::new(14), 4)?];
    let call = Call { id: 3, urgent: false, budget_ms: 0 };
    let ran = run(folder.path(), &[], &[hello(""), Message::Encode { call, rows: rows.clone() }, Message::Bye])?;
    let Some(Message::Ready(ready)) = ran.messages.first() else { return Err("ready".into()) };
    assert_eq!(usize::try_from(ready.width)?, WIDE / 2);
    let Some(Message::Vectors { width, values, .. }) = ran.messages.get(1) else { return Err("vectors".into()) };
    assert_eq!((usize::try_from(*width)?, values.len()), (WIDE / 2, WIDE / 2));
    assert!(apart(values, &loaded.embed(&rows)?) < 1e-5);
    Ok(())
}

#[test]
fn a_wrong_token_gets_failed_and_a_clean_exit() -> Tested {
    let (folder, _package, _loaded) = model(Kind::Qwen3, Pooled::Last)?;
    let ran = run(folder.path(), &["--token", "right"], &[hello("wrong")])?;
    assert_eq!(ran.code, Some(0));
    assert!(matches!(ran.messages.as_slice(), [Message::Failed { id: 0, .. }]));
    let accepted = run(folder.path(), &["--token", "right"], &[hello("right"), Message::Bye])?;
    assert!(matches!(accepted.messages.as_slice(), [Message::Ready(_)]));
    Ok(())
}

#[test]
fn a_folder_without_a_model_exits_with_one_and_says_what_is_missing() -> Tested {
    let empty = tempfile::tempdir()?;
    let ran = run(empty.path(), &[], &[])?;
    assert_eq!(ran.code, Some(1));
    assert!(ran.errors.starts_with("sift-model: ") && ran.errors.contains("config.json is missing"), "{}", ran.errors);
    let (folder, package, _loaded) = model(Kind::Qwen3, Pooled::Last)?;
    fs::remove_file(package.weights())?;
    let ran = run(folder.path(), &[], &[])?;
    assert_eq!(ran.code, Some(1));
    assert!(ran.errors.contains("model.safetensors is missing"), "{}", ran.errors);
    Ok(())
}

#[test]
fn listening_on_an_unusable_address_or_without_a_token_exits_with_one() -> Tested {
    let (folder, _package, _loaded) = model(Kind::Qwen3, Pooled::Last)?;
    let bad = run(folder.path(), &["--listen", "not an address", "--token", "t"], &[])?;
    assert_eq!(bad.code, Some(1));
    assert!(bad.errors.starts_with("sift-model: "), "{}", bad.errors);
    let tokenless = run(folder.path(), &["--listen", "127.0.0.1:0"], &[])?;
    assert_eq!(tokenless.code, Some(1));
    assert!(tokenless.errors.contains("give --token"), "{}", tokenless.errors);
    Ok(())
}

#[test]
fn the_worker_reports_its_version_and_refuses_unknown_options() -> Tested {
    let version = Command::new(env!("CARGO_BIN_EXE_sift-model")).arg("--version").output()?;
    assert_eq!(version.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&version.stdout).trim(), "sift-model 0.0.0");
    let unknown = Command::new(env!("CARGO_BIN_EXE_sift-model")).arg("--nonsense").output()?;
    assert_eq!(unknown.status.code(), Some(2));
    Ok(())
}

#[test]
fn an_engine_starts_the_worker_program_encodes_through_it_and_waits_for_it_to_end_when_dropped() -> Tested {
    let (_folder, package, _loaded) = model(Kind::Qwen3, Pooled::Last)?;
    let worker = Worker::start(Path::new(env!("CARGO_BIN_EXE_sift-model")), &package, Duration::from_secs(60))?;
    let rows = vec![row(&mut Seeded::new(5), 4)?, row(&mut Seeded::new(6), 2)?];
    let vectors = worker.encode(rows, Urgency::Bulk)?;
    assert_eq!(vectors.iter().map(Vec::len).collect::<Vec<_>>(), [WIDTH, WIDTH]);
    drop(worker);
    Ok(())
}

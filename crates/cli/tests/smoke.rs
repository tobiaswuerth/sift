use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

type Tested = Result<(), Box<dyn std::error::Error>>;

const RECORD: &str = "{\"id\": \"R-1\", \"title\": \"Quartz\", \"text\": \"A crystal keeps time.\"}\n";

fn binary() -> PathBuf {
    let packaged = std::env::var("SIFT_PACKAGED").ok().map(|path| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        root.join(format!("{path}{}", std::env::consts::EXE_SUFFIX))
    });
    packaged.unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_sift")))
}

fn sift(store: &Path, arguments: &[&str]) -> Result<Output, std::io::Error> {
    Command::new(binary()).arg("--store").arg(store).args(arguments).output()
}

fn shown(output: &Output, pointers: &[&str]) -> Result<Vec<Value>, serde_json::Error> {
    let value: Value = serde_json::from_slice(&output.stdout)?;
    Ok(pointers.iter().map(|pointer| value.pointer(pointer).cloned().unwrap_or(Value::Null)).collect())
}

fn said(store: &Path, arguments: &[&str]) -> Result<(Option<i32>, String), std::io::Error> {
    let output = sift(store, arguments)?;
    Ok((output.status.code(), String::from_utf8_lossy(&output.stderr).trim().to_owned()))
}

fn notes() -> Result<(TempDir, PathBuf, String), std::io::Error> {
    let folder = tempfile::tempdir()?;
    let source = folder.path().join("notes");
    fs::create_dir_all(source.join("it"))?;
    fs::write(source.join("it/vpn.md"), "# VPN access\n\nConnect with the wireguard client.\n")?;
    fs::write(source.join("items.jsonl"), format!("{RECORD}broken\n"))?;
    let store = folder.path().join("store");
    Ok((folder, store, source.to_string_lossy().into_owned()))
}

#[test]
fn a_sync_reports_what_it_did_and_fails_when_a_file_could_not_be_read() -> Tested {
    let (folder, store, source) = notes()?;
    let synced = sift(&store, &["sync", &source])?;
    assert_eq!(synced.status.code(), Some(1));
    let counts = shown(&synced, &["/added", "/passages", "/skipped", "/failed/0/path"])?;
    assert_eq!(counts, [json!(2), json!(2), json!(0), json!("items.jsonl")]);
    let stages = shown(&synced, &["/stages/0/stage", "/stages/4/stage", "/stages/5", "/failed/0/reason"])?;
    assert_eq!(stages.get(..3), Some(&[json!("list"), json!("index"), Value::Null][..]));
    assert!(stages.get(3).and_then(Value::as_str).is_some_and(|reason| reason.starts_with("line 2 is not JSON")));
    let measured = shown(&synced, &["/threads_busy", "/elapsed_ms", "/stages/4/work_ms", "/stages/4/units"])?;
    assert!(measured.iter().all(|number| number.as_f64().is_some_and(|number| number > 0.0)));
    fs::write(folder.path().join("notes/items.jsonl"), RECORD)?;
    let again = sift(&store, &["sync", &source])?;
    assert_eq!(again.status.code(), Some(0));
    assert_eq!(shown(&again, &["/unchanged", "/added", "/failed"])?, [json!(2), json!(0), json!([])]);
    Ok(())
}

#[test]
fn a_synced_folder_is_searched_read_and_counted() -> Tested {
    let (_folder, store, source) = notes()?;
    sift(&store, &["sync", &source])?;
    let found = sift(&store, &["search", "wireguard client", "--size", "500"])?;
    let hit = shown(&found, &["/hits/0/at", "/hits/0/under", "/hits/0/text", "/hits/0/copies", "/hits/1"])?;
    let text = "# VPN access\n\nConnect with the wireguard client.";
    assert_eq!(hit, [json!("it/vpn.md:1-3"), json!("VPN access"), json!(text), json!([]), Value::Null]);
    let rest = shown(&found, &["/partial", "/omitted/more", "/omitted/size", "/steps/2/step", "/steps/3"])?;
    assert_eq!(rest, [Value::Null, json!(0), json!([]), json!("assemble"), Value::Null]);
    let small = sift(&store, &["search", "wireguard", "--size", "20"])?;
    assert_eq!(shown(&small, &["/hits", "/omitted/size"])?, [json!([]), json!(["it/vpn.md:1-3"])]);
    let read = sift(&store, &["read", "items.jsonl#R-1:3"])?;
    let lines = shown(&read, &["/at", "/text", "/rest"])?;
    assert_eq!(lines, [json!("items.jsonl#R-1:3-3"), json!("A crystal keeps time."), Value::Null]);
    let status = sift(&store, &["status"])?;
    let counts = shown(&status, &["/documents", "/passages", "/dead_passages", "/segments", "/source", "/manifest"])?;
    assert_eq!(counts, [json!(2), json!(2), json!(0), json!(1), json!(source), json!(1)]);
    Ok(())
}

#[test]
fn a_command_that_cannot_run_says_why_and_fails() -> Tested {
    let (folder, store, source) = notes()?;
    sift(&store, &["sync", &source])?;
    let other = said(&store, &["sync", "elsewhere"])?;
    assert_eq!(other.0, Some(1));
    assert!(other.1.starts_with("sift: this store holds ") && other.1.ends_with("give elsewhere a store of its own"));
    let quoted = "sift: quoted text is not searchable yet, as this index keeps no word positions: leave the quotes out";
    assert_eq!(said(&store, &["search", "\"alpha\""])?, (Some(1), quoted.to_owned()));
    let unknown = "sift: no document `none.md` is held: take the path from a search hit";
    assert_eq!(said(&store, &["read", "none.md:1-2"])?, (Some(1), unknown.to_owned()));
    fs::write(folder.path().join("file"), b"")?;
    let refused = said(&folder.path().join("file"), &["status"])?;
    assert_eq!((refused.0, refused.1.starts_with("sift: ")), (Some(1), true));
    let absent = folder.path().join("absent").to_string_lossy().into_owned();
    let missing = sift(&folder.path().join("fresh"), &["sync", &absent])?;
    assert_eq!(missing.status.code(), Some(1));
    let reason = shown(&missing, &["/failed/0/reason"])?;
    assert!(reason.first().and_then(Value::as_str).is_some_and(|reason| reason.ends_with("is missing")));
    let version = Command::new(binary()).arg("--version").output()?;
    assert_eq!((version.status.code(), String::from_utf8_lossy(&version.stdout).trim()), (Some(0), "sift 0.0.0"));
    Ok(())
}

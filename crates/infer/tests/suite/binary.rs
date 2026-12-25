use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_infer::tether::STUCK_EXIT;
use sift_model::formula::Purpose;
use sift_proto::message::{Message, ModelWork, Ticket, VERSION};
use sift_proto::stream::{receive, send};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::homes;
use sift_testkit::seeded::Seeded;
use sift_testkit::stuck::stuck_on;
use sift_testkit::tiny::{TinyModel, WIDE, id, packaged};
use sift_testkit::vouched::{PaperFiles, joined, papers_in};

use crate::Tested;
use crate::rig::{WIDTH, apart, model, model_folder, row, runtime_folder};

pub(crate) struct Ran {
    pub(crate) code: Option<i32>,
    pub(crate) messages: Vec<Message>,
    pub(crate) errors: String,
}

pub(crate) fn run(folder: &Path, extra: &[&str], input: &[Message]) -> Result<Ran, Box<dyn std::error::Error>> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(folder).args(extra);
    ran(command, input)
}

pub(crate) fn ran(mut command: Command, input: &[Message]) -> Result<Ran, Box<dyn std::error::Error>> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut wire = Vec::new();
    for message in input {
        send(&mut wire, message)?;
    }
    let written = child.stdin.take().ok_or("stdin")?.write_all(&wire);
    let output = child.wait_with_output()?;
    if let Err(fault) = written
        && fault.kind() != io::ErrorKind::BrokenPipe
    {
        return Err(fault.into());
    }
    let mut from = output.stdout.as_slice();
    let mut messages = Vec::new();
    while let Some(message) = receive(&mut from)? {
        messages.push(message);
    }
    Ok(Ran { code: output.status.code(), messages, errors: String::from_utf8_lossy(&output.stderr).into_owned() })
}

pub(crate) fn hello(token: &str) -> Message {
    Message::Hello { version: VERSION, token: token.to_owned(), allowance: None }
}

const fn call(id: u64) -> Ticket {
    Ticket { id, urgent: false, budget_ms: 0 }
}

#[test]
fn the_worker_greets_encodes_and_ends_on_bye_over_stdin_and_stdout() -> Tested {
    let (folder, package, loaded) = model(TinyModel::Qwen3)?;
    let rows = vec![row(&mut Seeded::new(12), 5)?, row(&mut Seeded::new(13), 2)?];
    let session = [hello(""), Message::Encode { call: call(8), rows: rows.clone() }, Message::Bye];
    let ran = run(&model_folder(&folder, &package), &[], &session)?;
    assert_eq!((ran.code, ran.errors.as_str()), (Some(0), ""));
    assert_eq!(ran.messages.len(), 2);
    let Some(Message::Ready(ready)) = ran.messages.first() else { return Err("ready".into()) };
    let formula = package.formula();
    assert_eq!(
        (ready.front, ready.weights, ready.width, ready.most_tokens, ready.work, ready.device.as_str()),
        (package.name(), package.name(), formula.width, formula.most_tokens, ModelWork::Embeds, "cpu")
    );
    assert_eq!(ready.timing.shapes.len(), 6);
    let Some(Message::Vectors { id, width, values }) = ran.messages.get(1) else { return Err("vectors".into()) };
    assert_eq!((*id, usize::try_from(*width)?), (8, WIDTH));
    assert_eq!(values.len(), rows.len().saturating_mul(WIDTH));
    assert!(apart(values, &loaded.embed(&rows)?) < 1e-5);
    Ok(())
}

#[test]
fn the_worker_of_a_wide_model_reports_and_sends_the_width_it_keeps() -> Tested {
    let (folder, package, loaded) = model(TinyModel::Qwen3Wide)?;
    let rows = vec![row(&mut Seeded::new(14), 4)?];
    let session = [hello(""), Message::Encode { call: call(3), rows: rows.clone() }, Message::Bye];
    let ran = run(&model_folder(&folder, &package), &[], &session)?;
    let Some(Message::Ready(ready)) = ran.messages.first() else { return Err("ready".into()) };
    assert_eq!(usize::try_from(ready.width)?, WIDE / 2);
    let Some(Message::Vectors { width, values, .. }) = ran.messages.get(1) else { return Err("vectors".into()) };
    assert_eq!((usize::try_from(*width)?, values.len()), (WIDE / 2, WIDE / 2));
    assert!(apart(values, &loaded.embed(&rows)?) < 1e-5);
    Ok(())
}

#[test]
fn the_worker_ranks_rows_answers_an_empty_batch_with_none_and_refuses_to_embed() -> Tested {
    let (folder, package, loaded) = model(TinyModel::Ranker)?;
    let pairs = vec![row(&mut Seeded::new(21), 4)?, row(&mut Seeded::new(22), 6)?];
    let ask = Message::Rank { call: call(2), pairs: pairs.clone() };
    let empty = Message::Encode { call: call(3), rows: Vec::new() };
    let empty_rank = Message::Rank { call: call(4), pairs: Vec::new() };
    let ran = run(&model_folder(&folder, &package), &[], &[hello(""), ask, empty, empty_rank, Message::Bye])?;
    assert_eq!(ran.code, Some(0));
    let Some(Message::Ready(ready)) = ran.messages.first() else { return Err("ready".into()) };
    assert_eq!((ready.work, ready.width, package.formula().kind), (ModelWork::Ranks, 1, Purpose::Ranking));
    let Some(Message::Scores { id, values }) = ran.messages.get(1) else { return Err("scores".into()) };
    assert_eq!(*id, 2);
    assert!(apart(values, &loaded.score(&pairs)?) < 1e-5);
    let unembedded = "this model ranks and does not embed".to_owned();
    assert_eq!(ran.messages.get(2), Some(&Message::Refused { id: 3, reason: unembedded }));
    assert_eq!(ran.messages.get(3), Some(&Message::Scores { id: 4, values: Vec::new() }));
    Ok(())
}

#[test]
fn a_row_longer_than_the_model_allows_is_refused_and_the_worker_goes_on() -> Tested {
    let (folder, package, loaded) = model(TinyModel::Qwen3)?;
    let most = usize::try_from(package.formula().most_tokens)?;
    let too_long = most.saturating_add(1);
    let long = Message::Encode { call: call(5), rows: vec![vec![1_u32; too_long]] };
    let fine = Message::Encode { call: call(6), rows: vec![vec![1, 5, 2]] };
    let ran = run(&model_folder(&folder, &package), &[], &[hello(""), long, fine, Message::Bye])?;
    assert_eq!(ran.code, Some(0));
    let reason = format!("a row holds {too_long} tokens, more than the recipe's {most}: cut it to most_tokens");
    assert_eq!(ran.messages.get(1), Some(&Message::Refused { id: 5, reason }));
    let Some(Message::Vectors { id, values, .. }) = ran.messages.get(2) else { return Err("vectors".into()) };
    assert_eq!(*id, 6);
    assert!(apart(values, &loaded.embed(&[vec![1, 5, 2]])?) < 1e-5);
    Ok(())
}

#[test]
fn the_runtime_leaves_no_identifier_and_no_events_in_the_home_of_the_user() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let user = tempfile::tempdir()?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(model_folder(&folder, &package));
    homes::of_a_user(&mut command, user.path());
    let session = [hello(""), Message::Encode { call: call(8), rows: vec![vec![1, 2]] }, Message::Bye];
    let ran = ran(command, &session)?;
    assert_eq!((ran.code, ran.errors.as_str(), ran.messages.len()), (Some(0), "", 2));
    let left = fs::read_dir(user.path())?.map(|entry| Ok(entry?.file_name())).collect::<io::Result<Vec<_>>>()?;
    assert!(left.is_empty(), "{left:?}");
    Ok(())
}

#[test]
fn a_wrong_token_gets_failed_and_a_clean_exit() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let ran = run(&model_folder(&folder, &package), &["--token", "right"], &[hello("wrong")])?;
    assert_eq!(ran.code, Some(0));
    assert!(matches!(ran.messages.as_slice(), [Message::Failed { id: 0, .. }]));
    let accepted = run(&model_folder(&folder, &package), &["--token", "right"], &[hello("right"), Message::Bye])?;
    assert!(matches!(accepted.messages.as_slice(), [Message::Ready(_)]));
    Ok(())
}

pub(crate) fn reason(ran: &Ran) -> Message {
    let reason = ran.errors.trim_end().trim_start_matches("sift-model: ").to_owned();
    Message::Failed { id: 0, reason }
}

#[test]
fn a_worker_without_its_runtime_library_tells_its_engine_which_file_is_missing() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let bare = tempfile::tempdir()?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(bare.path()).arg("--package").arg(model_folder(&folder, &package));
    let ran = ran(command, &[hello("")])?;
    let library = format!("sift-model: the runtime library {}", bare.path().display());
    assert!(ran.errors.starts_with(&library) && ran.errors.contains("cannot be loaded"), "{}", ran.errors);
    assert_eq!((ran.code, ran.messages.as_slice()), (Some(1), [reason(&ran)].as_slice()));
    Ok(())
}

#[test]
fn a_package_that_does_not_open_exits_with_one_and_says_what_to_do() -> Tested {
    let empty = tempfile::tempdir()?;
    let ran = run(empty.path(), &[], &[])?;
    assert_eq!((ran.code, ran.messages.as_slice()), (Some(1), [reason(&ran)].as_slice()));
    assert!(
        ran.errors.starts_with("sift-model: ")
            && ran.errors.contains("holds no model package, as its package.json is missing: name the folder"),
        "{}",
        ran.errors
    );
    let broken = tempfile::tempdir()?;
    let named = broken.path().join("a".repeat(64));
    fs::create_dir_all(&named)?;
    fs::write(named.join("package.json"), b"not a recipe")?;
    let again = run(&named, &[], &[])?;
    assert_eq!(again.code, Some(1));
    assert!(again.errors.starts_with("sift-model: "), "{}", again.errors);
    assert!(again.errors.contains("build the package again with the packer"), "{}", again.errors);
    assert_eq!(again.errors.lines().count(), 1, "{}", again.errors);
    Ok(())
}

#[test]
fn a_caller_that_hangs_up_mid_message_ends_the_worker_with_an_error() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let runtime = runtime_folder()?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .arg("--runtime")
        .arg(&runtime)
        .arg("--package")
        .arg(model_folder(&folder, &package))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut wire = Vec::new();
    send(&mut wire, &hello(""))?;
    let unfinished = Message::Encode { call: call(1), rows: vec![vec![1, 2, 3]] }.encode();
    wire.extend(unfinished.get(..2).ok_or("a prefix")?);
    child.stdin.take().ok_or("stdin")?.write_all(&wire)?;
    let output = child.wait_with_output()?;
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(errors.starts_with("sift-model: "), "{errors}");
    let mut from = output.stdout.as_slice();
    assert!(matches!(receive(&mut from)?, Some(Message::Ready(_))));
    Ok(())
}

#[test]
fn a_worker_whose_engine_is_gone_in_the_middle_of_its_calls_ends() -> Tested {
    let (folder, package, _loaded) = model(TinyModel::Qwen3)?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .arg("--runtime")
        .arg(runtime_folder()?)
        .arg("--package")
        .arg(model_folder(&folder, &package))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let (mut to, mut from) = child.stdin.take().zip(child.stdout.take()).ok_or("pipes")?;
    send(&mut to, &hello(""))?;
    assert!(matches!(receive(&mut from)?, Some(Message::Ready(_))));
    let rows = vec![row(&mut Seeded::new(15), 40)?; 8];
    for id in 1..=6 {
        send(&mut to, &Message::Encode { call: call(id), rows: rows.clone() })?;
    }
    drop((to, from));
    let output = child.wait_with_output()?;
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{errors}");
    assert!(errors.starts_with("sift-model: ") && !errors.contains("the caller is gone"), "{errors}");
    Ok(())
}

#[test]
fn a_worker_stuck_in_a_call_when_its_engine_is_gone_exits_with_its_own_code_and_not_as_a_crash() -> Tested {
    let folder = tempfile::tempdir()?;
    let stuck = stuck_on(&packaged(folder.path(), TinyModel::ModernBert)?, "quartz")?;
    let mut child = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .arg("--runtime")
        .arg(runtime_folder()?)
        .arg("--package")
        .arg(stuck)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut to = child.stdin.take().ok_or("a pipe")?;
    send(&mut to, &hello(""))?;
    send(&mut to, &Message::Encode { call: call(1), rows: vec![vec![id("quartz").ok_or("a word")?]] })?;
    drop(to);
    let output = child.wait_with_output()?;
    let errors = String::from_utf8_lossy(&output.stderr);
    let said = "sift-model: the caller is gone and the model did not come to an end within 1 s: the program ends \
                without it\n";
    assert_eq!((output.status.code(), errors.as_ref()), (Some(i32::from(STUCK_EXIT)), said));
    Ok(())
}

pub(crate) struct Worker(pub(crate) Child);

impl Drop for Worker {
    fn drop(&mut self) {
        let ended = self.0.kill().and_then(|()| self.0.wait());
        assert!(ended.is_ok(), "{ended:?}");
    }
}

#[test]
fn a_worker_on_an_address_answers_over_tls_with_its_certificate_and_token() -> Tested {
    let (folder, package, loaded) = model(TinyModel::Qwen3)?;
    let papers = tempfile::tempdir()?;
    let PaperFiles { certificate, key } = papers_in(papers.path())?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("--package").arg(model_folder(&folder, &package));
    command.args(["--listen", "127.0.0.1:0", "--token", "right"]).arg("--certificate").arg(certificate).arg("--key");
    let mut worker = Worker(command.arg(key).stdin(Stdio::null()).stderr(Stdio::piped()).spawn()?);
    let mut said = String::new();
    BufReader::new(worker.0.stderr.take().ok_or("stderr")?).read_line(&mut said)?;
    let address = said.split(' ').nth(3).ok_or_else(|| said.clone())?;
    let rows = vec![row(&mut Seeded::new(8), 4)?];
    let call = Ticket { id: 3, urgent: false, budget_ms: 0 };
    let mut link = joined(address)?;
    for message in [hello("right"), Message::Encode { call, rows: rows.clone() }] {
        send(&mut link, &message)?;
    }
    assert!(matches!(receive(&mut link)?, Some(Message::Ready(_))), "{said}");
    let Some(Message::Vectors { values, .. }) = receive(&mut link)? else { return Err("vectors".into()) };
    assert!(apart(&values, &loaded.embed(&rows)?) < 1e-6);
    Ok(())
}

#[test]
fn a_worker_says_why_it_cannot_listen_before_it_looks_for_its_model_and_ends_without_one() -> Tested {
    let folder = tempfile::tempdir()?;
    let papers = papers_in(folder.path())?;
    let (absent, gone) = (folder.path().join("no package"), folder.path().join("gone.pem"));
    let [shown, proof, missing] =
        [&papers.certificate, &papers.key, &gone].map(|file| file.to_string_lossy().into_owned());
    let attempts = [
        ("not an address", "t", &shown, &proof, "socket address"),
        ("127.0.0.1:0", "", &shown, &proof, "other machines are answered only with a token: give --token"),
        ("127.0.0.1:0", "t", &missing, &proof, "gone.pem"),
        ("127.0.0.1:0", "t", &shown, &shown, "worker.pem"),
        ("127.0.0.1:0", "t", &shown, &proof, "no package"),
    ];
    for (address, token, certificate, key, why) in attempts {
        let given = ["--listen", address, "--token", token, "--certificate", certificate, "--key", key];
        let ran = run(&absent, &given, &[])?;
        assert_eq!(ran.code, Some(1), "{}", ran.errors);
        assert!(ran.errors.starts_with("sift-model: ") && ran.errors.contains(why), "{why}: {}", ran.errors);
        assert_eq!(ran.errors.contains("no package"), why == "no package", "{}", ran.errors);
    }
    let sound = ["--listen", "127.0.0.1:0", "--token", "t", "--certificate", &shown, "--key", &proof];
    let ran = run(&absent, &[sound.as_slice(), &["--layout", "no layout"]].concat(), &[])?;
    assert_eq!(ran.code, Some(1), "{}", ran.errors);
    assert!(ran.errors.starts_with("sift-model: ") && ran.errors.contains("no package"), "{}", ran.errors);
    Ok(())
}

#[test]
fn a_worker_that_listens_owes_a_certificate_and_does_nothing_else() -> Tested {
    let folder = Path::new("package");
    for (given, code, why) in [
        (["--listen", "127.0.0.1:0", "--token", "t"].as_slice(), 2, "--certificate <FILE>"),
        (&["--certificate", "a.pem", "--key", "a.key"], 2, "--listen <LISTEN>"),
        (&["entry", "--package", "package", "--name", "words"], 1, "a command runs no model: give --package"),
    ] {
        let ran = run(folder, given, &[])?;
        assert_eq!(ran.code, Some(code), "{given:?}: {}", ran.errors);
        assert!(ran.errors.contains(why), "{given:?}: {}", ran.errors);
    }
    let alone = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .args(["--token", "t", "entry", "--package", "package", "--name", "words"])
        .output()?;
    let said = String::from_utf8_lossy(&alone.stderr);
    assert!(said.contains("a command runs no model: give --package"), "{said}");
    Ok(())
}

#[test]
fn a_reading_error_becomes_a_runtime_breakdown() {
    let failure =
        sift_infer::session::Breakdown::from(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"));
    assert_eq!(failure.to_string(), "the runtime failed: denied");
}

#[test]
fn the_entry_command_prints_the_pinned_entry_of_a_tiny_package() -> Tested {
    let folder = tempfile::tempdir()?;
    let package = sift_testkit::tiny::packaged(folder.path(), TinyModel::Qwen3)?;
    let name = "tiny-package-4";
    let output = Command::new(env!("CARGO_BIN_EXE_sift-model"))
        .args(["entry", "--package"])
        .arg(&package)
        .args(["--name", name])
        .output()?;
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(30));
    let files = Disk::from(clock);
    let expected = sift_model::offered::entry(sift_model::provided::PROVIDED, &files, &package, name, deadline)?;
    assert_eq!(String::from_utf8(output.stdout)?, expected);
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

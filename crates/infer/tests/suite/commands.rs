use std::process::{Command, Output};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::{Clock, Deadline};
use sift_proto::worker::WorkerNews;
use sift_start::SEARCH_PATH;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::runtime::library;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::routes::RTX_PROVIDER;
use crate::talk::{Ended, Talk, program};

fn ran(arguments: &[&str]) -> Result<Output, std::io::Error> {
    Command::new(env!("CARGO_BIN_EXE_sift-model")).args(arguments).output()
}

fn said(ended: &Ended) -> WorkerNews {
    let reason = ended.errors.trim_end().trim_start_matches("sift-model: ").to_owned();
    WorkerNews::Failed { call: 0, model: 0, reason }
}

fn assert_failed_to_start(ended: &Ended, starts: &str) {
    assert_eq!(ended.code, Some(1), "{}", ended.errors);
    assert!(ended.errors.starts_with(starts), "{}", ended.errors);
    assert_eq!(ended.news, [said(ended)]);
}

#[test]
fn a_worker_without_its_runtime_library_tells_the_agent_which_file_is_missing() -> Tested {
    let bare = tempfile::tempdir()?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(bare.path());
    let ended = Talk::of(command)?.finish()?;
    assert_failed_to_start(&ended, &format!("sift-model: the runtime library {}", bare.path().display()));
    assert!(ended.errors.contains("cannot be loaded"), "{}", ended.errors);
    Ok(())
}

#[test]
fn a_worker_told_no_folder_takes_the_runtime_from_beside_its_own_program() -> Tested {
    let own = tempfile::tempdir_in(std::path::absolute(env!("CARGO_TARGET_TMPDIR"))?)?;
    let linked = own.path().join(format!("sift-model{}", std::env::consts::EXE_SUFFIX));
    std::fs::hard_link(env!("CARGO_BIN_EXE_sift-model"), &linked)?;
    let ended = Talk::of(Command::new(linked))?.finish()?;
    let name = library().ok_or("a runtime")?;
    let beside = own.path().join(name.file_name().ok_or("the runtime's name")?);
    assert_failed_to_start(&ended, &format!("sift-model: the runtime library {} cannot be loaded: ", beside.display()));
    Ok(())
}

#[test]
fn a_worker_refuses_the_libraries_of_a_folder_that_the_system_does_not_search() -> Tested {
    let (libraries, other) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let mut command = program()?;
    command.arg("--libraries").arg(libraries.path()).env(SEARCH_PATH, other.path());
    let ended = Talk::of(command)?.finish()?;
    let wanted = format!(
        "sift-model: the system does not search {} for libraries: put it into {SEARCH_PATH} first\n",
        libraries.path().display()
    );
    assert_eq!(ended.errors, wanted);
    assert_failed_to_start(&ended, "sift-model: ");
    Ok(())
}

#[test]
fn libraries_that_bring_a_runtime_of_their_own_are_run_by_it() -> Tested {
    let libraries = tempfile::tempdir()?;
    let runtime = library().ok_or("a runtime")?;
    for name in [runtime.file_name().ok_or("the runtime's name")?, RTX_PROVIDER.as_ref()] {
        std::fs::write(libraries.path().join(name), b"no library")?;
    }
    let mut command = program()?;
    command.arg("--libraries").arg(libraries.path()).env(SEARCH_PATH, libraries.path());
    let ended = Talk::of(command)?.finish()?;
    let brought = libraries.path().join(runtime.file_name().ok_or("the runtime's name")?);
    assert_failed_to_start(
        &ended,
        &format!("sift-model: the runtime library {} cannot be loaded: ", brought.display()),
    );
    Ok(())
}

#[test]
fn the_program_reports_its_version_and_refuses_what_it_does_not_know() -> Tested {
    let version = ran(&["--version"])?;
    assert_eq!(version.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&version.stdout).trim(), "sift-model 0.0.0");
    for (arguments, wanted) in [
        (["--nonsense"].as_slice(), "--nonsense"),
        (&["--package", "package"], "--package"),
        (&["trial"], "trial"),
        (&["engine", "--package", "p", "--builder", "b", "--fit"], "--fit"),
        (&["engine", "--package", "p", "--builder", "b", "--rows", "8"], "--rows"),
        (&["fetch", "voyage-4-nano", "--to", "folder"], "fetch"),
    ] {
        let refused = ran(arguments)?;
        let said = String::from_utf8_lossy(&refused.stderr);
        assert_eq!(refused.status.code(), Some(2), "{arguments:?}: {said}");
        assert!(said.contains("unrecognized") || said.contains("unexpected"), "{said}");
        assert!(said.contains(wanted), "{said}");
    }
    Ok(())
}

#[test]
fn an_engine_that_cannot_be_built_says_why_on_standard_output() -> Tested {
    let folder = tempfile::tempdir()?;
    let nowhere = folder.path().join("none").to_string_lossy().into_owned();
    let refused = ran(&["engine", "--package", &nowhere, "--builder", &nowhere])?;
    let (out, err) = (String::from_utf8_lossy(&refused.stdout), String::from_utf8_lossy(&refused.stderr));
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(out.trim_end(), err.trim_end().trim_start_matches("sift-model: "));
    assert!(out.contains("package.json is missing"), "{out}");
    Ok(())
}

#[test]
fn a_command_that_fails_says_nothing_on_standard_output() -> Tested {
    let folder = tempfile::tempdir()?;
    let empty = folder.path().to_string_lossy().into_owned();
    let refused = ran(&["entry", "--package", &empty, "--name", "words"])?;
    assert_eq!((refused.status.code(), refused.stdout.as_slice()), (Some(1), b"".as_slice()));
    assert!(String::from_utf8_lossy(&refused.stderr).starts_with("sift-model: "));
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

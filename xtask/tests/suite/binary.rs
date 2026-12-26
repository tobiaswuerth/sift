use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use serde_json::json;
use xtask::commands::{TREELESS, USAGE};
use xtask::guard::{GATE_FILE, RESERVED_COMMAND, UNREAD};

use crate::{Tested, put, real_root, repository};

fn guarded(input: &[u8], stand: &Path) -> std::io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("guard")
        .current_dir(stand)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(input)?;
    }
    child.wait_with_output()
}

fn shown(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn the_binary_prints_the_usage_and_fails_when_it_is_given_no_command() -> Tested {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask")).output()?;
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(shown(&output.stderr), format!("{USAGE}\n"));
    assert_eq!(shown(&output.stdout), "");
    Ok(())
}

#[test]
fn the_binary_refuses_a_run_told_of_a_turn_above_it_that_nobody_holds() -> Tested {
    let folder = tempfile::tempdir()?;
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["prove", "no-such-package-for-the-gate"])
        .env("SIFT_GATE_TURN", folder.path().join("holder"))
        .output()?;
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(shown(&output.stderr), format!("{}\n", xtask::turns::ENDED_ABOVE));
    Ok(())
}

#[test]
fn the_binary_fails_for_a_step_that_does_not_exist() -> Tested {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask")).args(["gate", "no-such-step"]).output()?;
    assert_eq!(output.status.code(), Some(1));
    let steps = xtask::steps::STEPS.iter().map(|step| step.name).collect::<Vec<_>>().join(", ");
    let unnamed = format!("`no-such-step` is no step of the gate, so nothing was run: name one of {steps}\n");
    assert_eq!(shown(&output.stderr), unnamed);
    Ok(())
}

#[test]
fn the_guard_refuses_a_call_it_cannot_read_and_lets_the_main_session_through() -> Tested {
    for input in [&b""[..], &[0xff, 0xfe], b"not json"] {
        let output = guarded(input, real_root())?;
        assert_eq!((output.status.code(), shown(&output.stderr)), (Some(2), format!("{UNREAD}\n")));
    }
    let root = real_root();
    let path = root.join("proof/seal").to_string_lossy().into_owned();
    let call = json!({"tool_name": "Write", "tool_input": {"file_path": path}});
    let output = guarded(call.to_string().as_bytes(), real_root())?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(0), String::new()));
    Ok(())
}

#[test]
fn the_guard_blocks_a_sub_agent_that_writes_a_gate_file_with_exit_code_two() -> Tested {
    let root = real_root();
    let path = root.join("proof/seal").to_string_lossy().into_owned();
    let call = json!({"tool_name": "Write", "tool_input": {"file_path": path}, "agent_id": "agent-1"});
    let output = guarded(call.to_string().as_bytes(), real_root())?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(2), format!("{path}: proof: {GATE_FILE}\n")));
    Ok(())
}

#[test]
fn the_guard_blocks_a_sub_agent_that_runs_a_reserved_command_with_exit_code_two() -> Tested {
    let word = ["git", "push"].join(" ");
    let call = json!({"tool_name": "Bash", "tool_input": {"command": word}, "agent_id": "agent-1"});
    let output = guarded(call.to_string().as_bytes(), real_root())?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(2), format!("{word}: {RESERVED_COMMAND}\n")));
    Ok(())
}

fn checkout() -> std::io::Result<tempfile::TempDir> {
    let folder = tempfile::tempdir()?;
    repository(folder.path())?;
    put(folder.path(), ".git/info/private", "harbor master\n")?;
    put(folder.path(), "xtask/Cargo.toml", "")?;
    put(folder.path(), "crates/one/src/lib.rs", "")?;
    Ok(folder)
}

#[test]
fn the_binary_works_on_the_tree_it_is_started_in_and_not_on_the_one_it_was_built_in() -> Tested {
    let folder = checkout()?;
    let below = folder.path().join("crates/one/src");
    let checked = |text: &str| {
        std::fs::write(below.join("message.txt"), text)?;
        Command::new(env!("CARGO_BIN_EXE_xtask")).args(["message", "message.txt"]).current_dir(&below).output()
    };
    let sound = checked("The harbor opens at dawn.\n")?;
    let unscanned = crate::private::unscanned();
    let code = i32::from(unscanned.is_some());
    let told = unscanned.map_or_else(String::new, |fault| format!("{fault}\n"));
    assert_eq!((sound.status.code(), shown(&sound.stderr)), (Some(code), told));
    let named = checked("Ask the harbor master.\n")?;
    let said = format!("the commit message holds private word 1 {}\n", xtask::private::LISTED);
    assert_eq!(named.status.code(), Some(1));
    assert!(shown(&named.stderr).starts_with(&said));
    Ok(())
}

#[test]
fn the_binary_started_outside_every_tree_says_so_and_does_nothing() -> Tested {
    let folder = tempfile::tempdir()?;
    let output = Command::new(env!("CARGO_BIN_EXE_xtask")).arg("debt").current_dir(folder.path()).output()?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(1), format!("{TREELESS}\n")));
    Ok(())
}

#[test]
fn the_guard_holds_the_repository_it_was_built_in_wherever_a_sub_agent_stands() -> Tested {
    let folder = checkout()?;
    let path = real_root().join("proof/seal").to_string_lossy().into_owned();
    let call = json!({"tool_name": "Write", "tool_input": {"file_path": path}, "agent_id": "agent-1"});
    let output = guarded(call.to_string().as_bytes(), folder.path())?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(2), format!("{path}: proof: {GATE_FILE}\n")));
    Ok(())
}

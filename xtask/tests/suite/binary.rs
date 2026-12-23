use std::io::Write;
use std::process::{Command, Output, Stdio};

use serde_json::json;
use xtask::commands::USAGE;
use xtask::guard::{GATE_FILE, RESERVED_COMMAND, UNREAD};

use crate::{Tested, real_root};

fn guarded(input: &[u8]) -> std::io::Result<Output> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("guard")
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
    assert_eq!(shown(&output.stderr), format!("{USAGE}\n"));
    Ok(())
}

#[test]
fn the_guard_refuses_a_call_it_cannot_read_and_lets_the_main_session_through() -> Tested {
    for input in [&b""[..], &[0xff, 0xfe], b"not json"] {
        let output = guarded(input)?;
        assert_eq!((output.status.code(), shown(&output.stderr)), (Some(2), format!("{UNREAD}\n")));
    }
    let root = real_root();
    let path = root.join("proof/seal").to_string_lossy().into_owned();
    let call = json!({"tool_name": "Write", "tool_input": {"file_path": path}});
    let output = guarded(call.to_string().as_bytes())?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(0), String::new()));
    Ok(())
}

#[test]
fn the_guard_blocks_a_sub_agent_that_writes_a_gate_file_with_exit_code_two() -> Tested {
    let root = real_root();
    let path = root.join("proof/seal").to_string_lossy().into_owned();
    let call = json!({"tool_name": "Write", "tool_input": {"file_path": path}, "agent_id": "agent-1"});
    let output = guarded(call.to_string().as_bytes())?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(2), format!("{path}: proof: {GATE_FILE}\n")));
    Ok(())
}

#[test]
fn the_guard_blocks_a_sub_agent_that_runs_a_reserved_command_with_exit_code_two() -> Tested {
    let word = ["git", "push"].join(" ");
    let call = json!({"tool_name": "Bash", "tool_input": {"command": word}, "agent_id": "agent-1"});
    let output = guarded(call.to_string().as_bytes())?;
    assert_eq!((output.status.code(), shown(&output.stderr)), (Some(2), format!("{word}: {RESERVED_COMMAND}\n")));
    Ok(())
}

#[test]
fn the_binary_succeeds_when_a_read_only_command_has_nothing_to_complain_about() -> Tested {
    let folder = tempfile::tempdir()?;
    let message = folder.path().join("message.txt");
    std::fs::write(&message, "The harbor opens at dawn.\n")?;
    let output = Command::new(env!("CARGO_BIN_EXE_xtask")).arg("message").arg(&message).output()?;
    assert_eq!(output.status.code(), Some(0));
    Ok(())
}

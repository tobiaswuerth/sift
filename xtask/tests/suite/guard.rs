use std::path::Path;

use serde_json::{Value, json};
use xtask::guard::{self, BLOCKED, GATE_FILE, RESERVED_COMMAND, UNREAD};

const ROOT: &str = "D:/work/one";

fn call(tool: &str, input: &Value) -> String {
    json!({"tool_name": tool, "tool_input": input, "agent_id": "agent-1"}).to_string()
}

fn said(tool: &str, input: &Value) -> Option<String> {
    guard::refusal(Path::new(ROOT), &call(tool, input))
}

fn shell(command: &str) -> Option<String> {
    said("Bash", &json!({"command": command}))
}

fn reserved(what: &str) -> String {
    format!("{what}: {RESERVED_COMMAND}")
}

fn gate(top: &str) -> String {
    format!("{top}: {GATE_FILE}")
}

#[test]
fn the_main_session_passes_and_a_call_the_guard_cannot_read_is_refused() {
    let main = json!({"tool_name": "Bash", "tool_input": {"command": "git commit -m x"}}).to_string();
    assert_eq!(guard::refusal(Path::new(ROOT), &main), None);
    let nameless = json!({"tool_input": {"command": "ls"}, "agent_id": "agent-1"}).to_string();
    for unread in ["", "not json", &nameless] {
        assert_eq!(guard::refusal(Path::new(ROOT), unread), Some(UNREAD.to_owned()), "{unread}");
    }
    let inputless = json!({"tool_name": "Bash", "agent_id": "agent-1"}).to_string();
    assert_eq!(guard::refusal(Path::new(ROOT), &inputless), None);
    assert_eq!(BLOCKED, 2);
}

#[test]
fn git_is_read_past_its_options_and_a_sub_agent_runs_only_its_reading_commands() {
    for (command, what) in [
        ("git commit -m x", "git commit"),
        ("Git Commit -m x", "git commit"),
        ("git  commit", "git commit"),
        ("git -C . commit", "git -c"),
        ("git -c core.hookspath=nul commit", "git -c"),
        ("git --git-dir .git commit", "git --git-dir"),
        ("git add -A", "git add"),
        ("git update-ref refs/heads/main HEAD~1", "git update-ref"),
        ("git branch -f main other", "git branch"),
        ("git cherry-pick abc", "git cherry-pick"),
        ("git revert abc", "git revert"),
        ("git apply change.patch", "git apply"),
        ("git config user.name other", "git config"),
        ("\"C:/Program Files/Git/bin/git.exe\" commit", "git commit"),
        ("sh -c \"git push\"", "git push"),
        ("git status && git commit -m x", "git commit"),
    ] {
        assert_eq!(shell(command), Some(reserved(what)), "{command}");
    }
    for command in [
        "git status",
        "git diff --stat",
        "git log --oneline -5",
        "git show HEAD:AGENTS.md",
        "git config --get core.hooksPath",
        "git branch --show-current",
        "git branch",
        "git --no-pager log",
    ] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn the_gate_tool_is_not_asked_to_seal_record_sign_or_prove_by_any_name() {
    for (command, what) in [
        ("cargo xtask seal", "xtask seal"),
        ("cargo xtask  api", "xtask api"),
        ("cargo run -p xtask -- seal", "xtask seal"),
        ("target/debug/xtask.exe sign", "xtask sign"),
        ("cargo xtask attest crates/one opus", "xtask attest"),
        ("cargo xtask adopt crates/one", "xtask adopt"),
        ("cargo xtask prove crates/one", "xtask prove"),
    ] {
        assert_eq!(shell(command), Some(reserved(what)), "{command}");
    }
    for command in ["cargo xtask gate structure", "cargo xtask debt", "cargo xtask gate sealed", "cargo clean"] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn a_shell_write_to_the_gate_is_refused_under_any_spelling_of_its_path() {
    for (command, top) in [
        ("echo x > ./xtask/src/lib.rs", "xtask"),
        ("echo x >> /d/work/one/xtask/src/lib.rs", "xtask"),
        ("echo x > /mnt/d/work/one/Cargo.toml", "Cargo.toml"),
        ("echo x > ./Cargo.toml", "Cargo.toml"),
        ("echo x > \\\\?\\D:\\work\\one\\AGENTS.md", "AGENTS.md"),
        ("cd xtask && echo x > src/lib.rs", "xtask"),
        ("python -c \"open('xtask/src/lib.rs','w')\"", "xtask"),
        ("powershell -c \"[IO.File]::WriteAllText('notes.txt','x')\" ; type hooks/pre-commit", "hooks"),
        ("sed -ri 's/a/b/' xtask/src/lib.rs", "xtask"),
        ("sed --in-place 's/a/b/' clippy.toml", "clippy.toml"),
        ("perl -pi -e 's/a/b/' AGENTS.md", "AGENTS.md"),
        ("rm -rf .git/sift-guard", ".git"),
        ("cp elsewhere.exe D:/work/one/.git/sift-guard/xtask.exe", ".git"),
        ("Set-Content -Path supply-chain/config.toml -Value x", "supply-chain"),
        ("mv notes.txt proof/seal", "proof"),
        ("cp a b && cat xtask/src/lib.rs", "xtask"),
        ("cd D:/elsewhere && cat > Cargo.toml", "Cargo.toml"),
    ] {
        assert_eq!(shell(command), Some(gate(top)), "{command}");
    }
    for command in [
        "sed -n 1,40p xtask/src/steps.rs",
        "cat xtask/src/lib.rs",
        "grep -n sign xtask/src/expectations.rs",
        "cargo xtask gate structure > log.txt 2>&1",
        "cargo xtask gate structure 2>&1 | tee log.txt",
        "cat > D:/elsewhere/Cargo.toml",
        "echo x > crates/one/src/lib.rs",
        "cp xtask.txt notes/xtask.txt",
    ] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn any_tool_that_is_not_a_reader_is_held_to_the_gate_by_every_path_key() {
    let path = |path: &str| json!({"file_path": path});
    assert_eq!(
        said("Write", &path("D:/work/one/xtask/src/lib.rs")),
        Some(format!("D:/work/one/xtask/src/lib.rs: xtask: {GATE_FILE}"))
    );
    assert_eq!(
        said("Edit", &path("d:\\WORK\\one\\XTASK\\src\\lib.rs")),
        Some(format!("d:\\WORK\\one\\XTASK\\src\\lib.rs: xtask: {GATE_FILE}"))
    );
    assert_eq!(
        said("Write", &path("\\\\?\\D:\\work\\one\\Cargo.toml")),
        Some(format!("\\\\?\\D:\\work\\one\\Cargo.toml: Cargo.toml: {GATE_FILE}"))
    );
    assert_eq!(
        said("Write", &path("D:/work/one/crates/../.git/sift-guard/xtask.exe")),
        Some(format!("D:/work/one/crates/../.git/sift-guard/xtask.exe: .git: {GATE_FILE}"))
    );
    assert_eq!(
        said("NotebookEdit", &json!({"notebook_path": "proof/seal"})),
        Some(format!("proof/seal: proof: {GATE_FILE}"))
    );
    assert_eq!(
        said("SomeNewTool", &json!({"path": "hooks/pre-commit"})),
        Some(format!("hooks/pre-commit: hooks: {GATE_FILE}"))
    );
    for (tool, input) in [
        ("Read", path("D:/work/one/xtask/src/lib.rs")),
        ("Grep", json!({"path": "D:/work/one/xtask", "pattern": "fn"})),
        ("Glob", json!({"path": "xtask", "pattern": "*.rs"})),
        ("Write", path("D:/work/one/crates/one/src/lib.rs")),
        ("Write", path("D:/work/elsewhere/xtask/src/lib.rs")),
        ("Write", path("D:/work/one/xtask-notes.md")),
    ] {
        assert_eq!(said(tool, &input), None, "{tool} {input}");
    }
    assert_eq!(said("Monitor", &json!({"command": "git push"})), Some(reserved("git push")));
}

#[test]
fn a_root_without_a_drive_letter_and_git_without_a_command_are_read_as_well() {
    let root = Path::new("/work/one");
    let refused = |command: &str| guard::refusal(root, &call("Bash", &json!({"command": command})));
    assert_eq!(refused("echo x > /work/one/xtask/src/lib.rs"), Some(gate("xtask")));
    assert_eq!(refused("git --version"), None);
    assert_eq!(refused("git"), None);
}

#[test]
fn reading_or_standing_in_the_gate_is_free_and_a_stream_of_a_gate_file_is_held_like_the_file() {
    assert_eq!(shell("echo x > proof/seal:hidden"), Some(gate("proof")));
    for command in
        ["cat proof/seal > copy.txt", "cd proof && ls", "cat /proof/seal", "echo x > C:/elsewhere/proof/seal"]
    {
        assert_eq!(shell(command), None, "{command}");
    }
}

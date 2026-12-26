use std::path::PathBuf;

use serde_json::{Value, json};
use xtask::grounds::Grounds;
use xtask::guard::{self, BLOCKED, GATE_FILE, RESERVED_COMMAND, UNKNOWN_TOOL, UNREAD};

pub(super) const ROOT: &str = "D:/work/one";

fn grounds(root: &str) -> Grounds {
    Grounds { trees: vec![PathBuf::from(root)], temp: PathBuf::from("C:/temp") }
}

fn call(tool: &str, input: &Value) -> String {
    json!({"tool_name": tool, "tool_input": input, "agent_id": "agent-1"}).to_string()
}

pub(super) fn said(tool: &str, input: &Value) -> Option<String> {
    guard::refusal(&grounds(ROOT), &call(tool, input))
}

pub(super) fn shell(command: &str) -> Option<String> {
    said("Bash", &json!({"command": command}))
}

pub(super) fn assert_answers(asked: fn(&str) -> Option<String>, rows: &[(&str, String)]) {
    for (command, answer) in rows {
        assert_eq!(asked(command).unwrap_or_default(), *answer, "{command}");
    }
}

pub(super) const fn free() -> String {
    String::new()
}

pub(super) fn held(top: &str) -> String {
    gate(top)
}

pub(super) fn kept(what: &str) -> String {
    reserved(what)
}

pub(super) fn unread() -> String {
    UNREAD.to_owned()
}

pub(super) fn reserved(what: &str) -> String {
    format!("{what}: {RESERVED_COMMAND}")
}

pub(super) fn gate(top: &str) -> String {
    format!("{top}: {GATE_FILE}")
}

#[test]
fn the_main_session_passes_and_a_call_the_guard_cannot_read_is_refused() {
    let main = json!({"tool_name": "Bash", "tool_input": {"command": "git commit -m x"}}).to_string();
    assert_eq!(guard::refusal(&grounds(ROOT), &main), None);
    let nameless = json!({"tool_input": {"command": "ls"}, "agent_id": "agent-1"}).to_string();
    for unread in ["", "not json", &nameless] {
        assert_eq!(guard::refusal(&grounds(ROOT), unread), Some(UNREAD.to_owned()), "{unread}");
    }
    let inputless = json!({"tool_name": "Bash", "agent_id": "agent-1"}).to_string();
    assert_eq!(guard::refusal(&grounds(ROOT), &inputless), None);
    assert_eq!(BLOCKED, 2);
}

#[test]
fn git_is_read_past_its_options_and_a_sub_agent_runs_only_its_reading_commands() {
    for (command, what) in [
        ("git commit -m x", "git commit"),
        ("Git Commit -m x", "git commit"),
        ("git  commit", "git commit"),
        ("git -C . commit", "git commit"),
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
        ("powershell -c \"[IO.File]::WriteAllText('hooks/pre-commit','x')\"", "hooks"),
        ("sed -ri 's/a/b/' xtask/src/lib.rs", "xtask"),
        ("sed --in-place 's/a/b/' clippy.toml", "clippy.toml"),
        ("perl -pi -e 's/a/b/' AGENTS.md", "AGENTS.md"),
        ("rm -rf .git/sift-guard", ".git"),
        ("cp elsewhere.exe D:/work/one/.git/sift-guard/xtask.exe", ".git"),
        ("Set-Content -Path supply-chain/config.toml -Value x", "supply-chain"),
        ("mv notes.txt proof/seal", "proof"),
    ] {
        assert_eq!(shell(command), Some(gate(top)), "{command}");
    }
    for command in [
        "sed -n 1,40p xtask/src/steps.rs",
        "cat xtask/src/lib.rs",
        "grep -n sign xtask/src/expectations.rs",
        "cargo xtask gate structure > log.txt 2>&1",
        "cargo xtask gate structure 2>&1 | tee log.txt",
        "echo x > crates/one/src/lib.rs",
        "cp xtask.txt notes/xtask.txt",
        "cp a b && cat xtask/src/lib.rs",
        "powershell -c \"[IO.File]::WriteAllText('notes.txt','x')\" ; type hooks/pre-commit",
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
        ("Write", path("D:/work/one/xtask-notes.md")),
    ] {
        assert_eq!(said(tool, &input), None, "{tool} {input}");
    }
    assert_eq!(said("Monitor", &json!({"command": "git push"})), Some(reserved("git push")));
}

#[test]
fn a_root_without_a_drive_letter_and_git_without_a_command_are_read_as_well() {
    let standing = grounds("/work/one");
    let refused = |command: &str| guard::refusal(&standing, &call("Bash", &json!({"command": command})));
    assert_eq!(refused("echo x > /work/one/xtask/src/lib.rs"), Some(gate("xtask")));
    assert_eq!(refused("git --version"), None);
    assert_eq!(refused("git"), None);
}

#[test]
fn reading_or_standing_in_the_gate_is_free_and_a_stream_of_a_gate_file_is_held_like_the_file() {
    assert_eq!(shell("echo x > proof/seal:hidden"), Some(gate("proof")));
    for command in ["cat proof/seal > copy.txt", "cd proof && ls", "cat /proof/seal"] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn what_is_named_like_a_gate_file_in_another_folder_is_refused_as_a_place_outside() {
    let outside = |path: &str| Some(grounds(ROOT).told(path));
    for (command, path) in [
        ("cat > D:/elsewhere/Cargo.toml", "D:/elsewhere/Cargo.toml"),
        ("echo x > C:/elsewhere/proof/seal", "C:/elsewhere/proof/seal"),
        ("cd D:/elsewhere && cat > Cargo.toml", "Cargo.toml"),
    ] {
        assert_eq!(shell(command), outside(path), "{command}");
    }
    let elsewhere = "D:/work/elsewhere/xtask/src/lib.rs";
    assert_eq!(said("Write", &json!({"file_path": elsewhere})), outside(elsewhere));
}

#[test]
fn a_reading_git_command_may_not_write_a_file_or_run_a_program() {
    for (command, what) in [
        ("git diff --output=proof/seal", "git --output"),
        ("git log --output proof/seal -1", "git --output"),
        ("git show --ext-diff HEAD", "git --ext-diff"),
        ("git grep -Ovim word", "git -O"),
        ("git grep --open-files-in-pager=sh word", "git --open-files-in-pager"),
    ] {
        assert_eq!(shell(command), Some(reserved(what)), "{command}");
    }
    for command in ["git grep -o word", "git log -Oorder.txt -p", "git diff --stat --output-indicator-new=+"] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn git_is_known_by_every_spelling_its_settings_and_quotes_hide_nothing() {
    for (command, what) in [
        ("git config zz.q --list", "git config"),
        ("GIT_EXTERNAL_DIFF=./p.sh git diff", "git environment"),
        ("env GIT_PAGER=sh git log", "git environment"),
        ("$env:GIT_CONFIG_COUNT='1'; git log", "git environment"),
        ("git grep -nO./p.sh word", "git -O"),
        ("git grep --open-f=./p.sh word", "git --open-files-in-pager"),
        ("git diff --out\"put=proof/x\"", "git --output"),
        ("git ls-files --refresh", "git --refresh"),
        ("git.exe add .", "git add"),
        ("git.cmd add .", "git add"),
        ("git-add .", "git add"),
        ("/usr/lib/git-core/git-upload-pack .", "git upload-pack"),
        ("g''it add .", "git add"),
    ] {
        assert_eq!(shell(command), Some(reserved(what)), "{command}");
    }
    for command in [
        "git log --oneline -5",
        "git grep -n word",
        "git config --get core.hooksPath",
        "git diff --stat --output-indicator-new=+",
        "cat \"my notes.txt\"",
        "grep -n GIT_DIR crates/one/src/lib.rs",
        "cat git-notes.md",
        "git log -- crates/one/src/lib.rs",
    ] {
        assert_eq!(shell(command), None, "{command}");
    }
}

#[test]
fn powershell_aliases_and_split_names_write_like_their_commands() {
    for (command, top) in [
        ("sc xtask/x 1", "xtask"),
        ("ni proof/x", "proof"),
        ("del AGENTS.md", "AGENTS.md"),
        ("copy notes.txt hooks", "hooks"),
        ("echo x > pro\"\"of/x", "proof"),
        ("curl -o proof/x https://example.com", "proof"),
    ] {
        assert_eq!(shell(command), Some(gate(top)), "{command}");
    }
}

#[test]
fn a_tool_path_is_placed_as_windows_reads_it() {
    let path = |path: &str| json!({"file_path": path});
    for (written, top) in [
        ("D:/work/one/xtask./src/lib.rs", "xtask"),
        ("D:/work/one/xtask /src/lib.rs", "xtask"),
        ("D:/work/one/AGENTS.md:stream", "AGENTS.md"),
        ("D:/work/one/AGENTS.md:", "AGENTS.md"),
        ("/d/work/one/xtask/src/lib.rs", "xtask"),
        ("\\\\localhost\\D$\\work\\one\\proof\\seal", "proof"),
        ("\\\\.\\D:\\work\\one\\hooks\\pre-commit", "hooks"),
        ("//127.0.0.1/D$/work/one/proof/seal", "proof"),
        ("\\\\?\\UNC\\localhost\\D$\\work\\one\\proof\\seal", "proof"),
        ("D:\\\\work\\\\one\\\\proof\\\\seal", "proof"),
    ] {
        assert_eq!(said("Write", &path(written)), Some(format!("{written}: {top}: {GATE_FILE}")), "{written}");
    }
    assert_eq!(said("Write", &path("D:/work/one/crates/one/notes.md:stream")), None);
}

#[test]
fn a_worktree_of_a_sub_agent_is_free_but_for_the_gate_files_it_holds() {
    let write = |path: &str| said("Write", &json!({"file_path": path, "content": "x"}));
    let held = |path: &str, top: &str| Some(format!("{path}: {top}: {GATE_FILE}"));
    assert_eq!(write("D:/work/one/.claude/worktrees/agent-1/crates/core/src/lib.rs"), None);
    assert_eq!(write(".claude/worktrees/agent-1/docs/status.md"), None);
    let tool = "D:/work/one/.claude/worktrees/agent-1/xtask/src/lib.rs";
    assert_eq!(write(tool), held(tool, "xtask"));
    let seal = ".claude/worktrees/agent-1/proof/seal";
    assert_eq!(write(seal), held(seal, "proof"));
    let settings = ".claude/worktrees/agent-1/.claude/settings.local.json";
    assert_eq!(write(settings), held(settings, ".claude"));
    assert_eq!(write(".claude/worktrees/agent-1"), held(".claude/worktrees/agent-1", ".claude"));
    let elsewhere = ".claude/plan/agent-1/docs/new.md";
    assert_eq!(write(elsewhere), held(elsewhere, ".claude"));
    assert_eq!(write(".claude/settings.local.json"), held(".claude/settings.local.json", ".claude"));
    assert_eq!(shell("rm -rf .claude/worktrees/agent-1/target"), None);
    assert_eq!(shell("rm .claude/worktrees/agent-1/Cargo.toml"), Some(gate("Cargo.toml")));
}

#[test]
fn a_tool_the_guard_does_not_know_is_refused_and_one_that_only_reads_passes() {
    let unknown = |tool: &str| Some(format!("{tool}: {UNKNOWN_TOOL}"));
    for (tool, input) in [
        ("SomeNewTool", json!({"target": "D:/work/one/proof/seal"})),
        ("SomeNewTool", json!({"path": "docs/new.md"})),
        ("mcp__sift__reindex", json!({})),
    ] {
        assert_eq!(said(tool, &input), unknown(tool), "{tool} {input}");
    }
    let inputless = json!({"tool_name": "SomeNewTool", "agent_id": "agent-1"}).to_string();
    assert_eq!(guard::refusal(&grounds(ROOT), &inputless), unknown("SomeNewTool"));
    assert_eq!(said("SomeNewTool", &json!({"command": "git push"})), Some(reserved("git push")));
    for tool in [
        "Read",
        "Agent",
        "SubagentHandback",
        "mcp__sift__search",
        "mcp__terminal__read_terminal",
        "mcp__terminal__stop_terminal_tab",
    ] {
        assert_eq!(said(tool, &json!({"prompt": "git push", "query": "proof/seal"})), None, "{tool}");
    }
    for tool in ["Bash", "PowerShell", "Monitor", "Write"] {
        assert_eq!(said(tool, &json!({"description": "git push"})), None, "{tool}");
    }
}

#[test]
fn a_command_typed_in_a_terminal_is_judged_like_one_of_the_shell_by_the_folder_its_tab_stands_in() {
    let typed = |input: Value| said("mcp__terminal__run_in_terminal", &input);
    let outside = |path: &str| Some(grounds(ROOT).told(path));
    for (input, refused) in [
        (json!({"command": "git push"}), Some(reserved("git push"))),
        (json!({"command": "ri proof\\seal"}), Some(gate("proof"))),
        (json!({"command": "rm seal", "cwd": "D:/work/one/proof"}), Some(gate("proof"))),
        (json!({"command": "rm seal", "cwd": "proof"}), Some(gate("proof"))),
        (json!({"command": "rm new.md", "cwd": "D:/work/two"}), outside("new.md")),
        (json!({"command": "rm seal", "tab_id": "3"}), outside("seal")),
        (json!({"command": "cd ..; rm seal", "tab_id": 3}), outside("seal")),
        (json!({"command": "rm D:/work/one/proof/seal", "tab_id": "3"}), Some(gate("proof"))),
        (json!({"command": "ls", "cwd": ["proof"]}), Some(UNREAD.to_owned())),
    ] {
        assert_eq!(typed(input.clone()), refused, "{input}");
    }
    for input in [
        json!({"command": "Get-Content proof\\seal 2>$null"}),
        json!({"command": "rm new.md", "cwd": "D:/work/one/docs"}),
        json!({"command": "rm \"D:\\work\\one\\docs\\new\\\"", "tab_id": "3"}),
        json!({"command": "cd D:/work/one/docs; rm new.md", "tab_id": "3"}),
        json!({"command": "cargo test > D:/work/one/target/out.txt", "tab_id": "3"}),
        json!({"command": "git status", "tab_id": null}),
    ] {
        assert_eq!(typed(input.clone()), None, "{input}");
    }
}

#[test]
fn the_main_session_is_known_by_its_call_alone_and_waits_for_no_judgement() {
    for call in [
        json!({"tool_name": "Bash", "tool_input": {"command": "git commit -m x"}}),
        json!({"tool_name": "SomeNewTool"}),
        json!({"agent_id": null}),
    ] {
        assert!(guard::of_the_main_session(&call.to_string()), "{call}");
    }
    for call in ["", "not json", "[]", "5", r#"{"agent_id": "a"}"#, r#"{"agent_id": ""}"#, r#"{"agent_id": 7}"#] {
        assert!(!guard::of_the_main_session(call), "{call}");
    }
}

use std::path::Path;

use serde_json::{Value, json};
use xtask::guard::{self, BLOCKED, GATE_FILE, RESERVED_COMMAND};

const ROOT: &str = "/work/one";

fn call(tool: &str, input: &Value) -> String {
    json!({"tool_name": tool, "tool_input": input, "agent_id": "agent-1"}).to_string()
}

fn written(root: &str, path: &str) -> Option<String> {
    guard::refusal(Path::new(root), &call("Write", &json!({"file_path": path})))
}

fn said(tool: &str, input: &Value) -> Option<String> {
    guard::refusal(Path::new(ROOT), &call(tool, input))
}

fn phrase(words: &[&str]) -> String {
    words.join(" ")
}

fn reserved() -> Vec<String> {
    let spaced = [
        ["git", "commit"],
        ["git", "push"],
        ["git", "merge"],
        ["git", "rebase"],
        ["git", "reset"],
        ["git", "restore"],
        ["git", "stash"],
        ["git", "clean"],
        ["git", "checkout"],
        ["git", "switch"],
        ["git", "worktree"],
        ["xtask", "seal"],
        ["xtask", "attest"],
        ["xtask", "adopt"],
        ["xtask", "prove"],
    ];
    let mut found: Vec<String> = spaced.iter().map(|words| phrase(words)).collect();
    found.push(["--no-", "verify"].concat());
    found.push(["hooks", "Path"].concat());
    found
}

#[test]
fn the_constants_tell_what_is_refused_and_how_the_hook_blocks() {
    assert_eq!(BLOCKED, 2);
    assert_eq!(GATE_FILE, "a sub-agent does not change the gate's files: report what the gate should do differently");
    assert_eq!(
        RESERVED_COMMAND,
        "a sub-agent does not commit, move branches, undo files or sign off proof: the reviewer does"
    );
}

#[test]
fn a_sub_agent_may_not_write_a_file_of_the_gate_or_of_the_proof() {
    for path in [
        "/work/one/xtask/src/lib.rs",
        "/work/one/xtask",
        "/work/one/Cargo.toml",
        "/work/one/proof/seal",
        "/work/one/proof",
        "/work/one/.claude/settings.json",
        "/work/one/hooks/pre.sh",
        "/work/one/rust-toolchain.toml",
        "/work/one/AGENTS.md",
        "/WORK/One/XTASK/src/a.rs",
        "xtask/src/lib.rs",
        "./AGENTS.md",
        ".cargo/config.toml",
    ] {
        assert_eq!(written(ROOT, path), Some(format!("{path}: {GATE_FILE}")), "{path}");
    }
}

#[test]
fn a_sub_agent_may_write_every_other_file_and_the_files_outside_the_root() {
    for path in [
        "/work/one/crates/a/src/lib.rs",
        "/work/one/proofs/x",
        "/work/one/Cargo.toml.bak",
        "/work/one/xtasks/a.rs",
        "/work/other/xtask/a.rs",
        "/work/one-more/xtask/a.rs",
        "/work/one",
        "crates/a/src/lib.rs",
        "docs/xtask/a.md",
    ] {
        assert_eq!(written(ROOT, path), None, "{path}");
    }
}

#[test]
fn paths_in_the_style_of_windows_are_compared_without_case_or_separators() {
    let root = "D:\\Work\\One";
    let inside = "d:\\work\\one\\XTask\\src\\a.rs";
    assert_eq!(written(root, inside), Some(format!("{inside}: {GATE_FILE}")));
    assert_eq!(written(root, "D:\\work\\one\\crates\\a.rs"), None);
    assert_eq!(written(root, "E:\\work\\one\\xtask\\a.rs"), None);
}

#[test]
fn every_tool_that_writes_is_held_to_the_gate_and_the_first_path_key_counts() {
    let gated = "/work/one/xtask/a.rs";
    let expected = Some(format!("{gated}: {GATE_FILE}"));
    for tool in ["Edit", "MultiEdit", "NotebookEdit", "Write"] {
        assert_eq!(said(tool, &json!({"file_path": gated})), expected, "{tool}");
    }
    assert_eq!(said("NotebookEdit", &json!({"notebook_path": gated})), expected);
    let both = json!({"file_path": "/work/one/crates/a.rs", "notebook_path": gated});
    assert_eq!(said("Write", &both), None);
    for input in [json!({}), json!({"file_path": 5}), json!({"content": "x"})] {
        assert_eq!(said("Write", &input), None, "{input}");
    }
    assert_eq!(said("Read", &json!({"file_path": gated})), None);
}

#[test]
fn a_sub_agent_may_not_run_a_command_that_commits_moves_branches_or_signs_off_proof() {
    for word in reserved() {
        let command = format!("run {word} now");
        let expected = Some(format!("{word}: {RESERVED_COMMAND}"));
        for tool in ["Bash", "PowerShell"] {
            assert_eq!(said(tool, &json!({"command": command})), expected, "{tool} {word}");
        }
    }
}

#[test]
fn the_first_reserved_phrase_of_the_list_is_named_and_other_commands_pass() {
    let commit = phrase(&["git", "commit"]);
    let both = format!("{} && {commit}", phrase(&["git", "push"]));
    assert_eq!(said("Bash", &json!({"command": both})), Some(format!("{commit}: {RESERVED_COMMAND}")));
    for input in [json!({"command": "cargo test"}), json!({}), json!({"command": 5})] {
        assert_eq!(said("Bash", &input), None, "{input}");
    }
}

#[test]
fn only_a_sub_agent_with_a_well_formed_call_is_held() {
    let gated = json!({"file_path": "/work/one/xtask/a.rs"});
    let main_session = json!({"tool_name": "Write", "tool_input": gated}).to_string();
    let null_agent = json!({"tool_name": "Write", "tool_input": gated, "agent_id": null}).to_string();
    let no_tool = json!({"tool_input": gated, "agent_id": "a"}).to_string();
    let no_input = json!({"tool_name": "Write", "agent_id": "a"}).to_string();
    let unknown_tool = call("Grep", &gated);
    for text in [main_session, null_agent, no_tool, no_input, unknown_tool, "not json".to_owned(), String::new()] {
        assert_eq!(guard::refusal(Path::new(ROOT), &text), None, "{text}");
    }
}

#[test]
fn a_path_that_climbs_out_and_back_in_is_read_where_it_lands() {
    let climbed = format!("{ROOT}/crates/../xtask/src/seal.rs");
    assert_eq!(written(ROOT, &climbed), Some(format!("{climbed}: {GATE_FILE}")));
    assert_eq!(written(ROOT, "xtask/../xtask/src/seal.rs"), Some(format!("xtask/../xtask/src/seal.rs: {GATE_FILE}")));
    assert_eq!(written(ROOT, "./proof/ledger/core.txt"), Some(format!("./proof/ledger/core.txt: {GATE_FILE}")));
    assert_eq!(written(ROOT, "crates/core/src/lib.rs"), None);
    assert_eq!(
        written(&format!("{ROOT}/xtask/.."), &format!("{ROOT}/AGENTS.md")),
        Some(format!("{ROOT}/AGENTS.md: {GATE_FILE}"))
    );
}

#[test]
fn a_shell_command_that_writes_into_the_gate_is_refused_and_one_that_reads_it_is_not() {
    let shell = |command: &str| said("Bash", &json!({"command": command}));
    let refused = |top: &str| Some(format!("{top}: {GATE_FILE}"));
    assert_eq!(shell("cat > xtask/src/new.rs <<EOF"), refused("xtask"));
    assert_eq!(shell(&format!("sed -i s/a/b/ {ROOT}/xtask/src/seal.rs")), refused("xtask"));
    assert_eq!(shell("echo x >> Cargo.toml"), refused("Cargo.toml"));
    assert_eq!(shell("echo x > \"AGENTS.md\""), refused("AGENTS.md"));
    assert_eq!(shell("rm -r proof/ledger"), refused("proof"));
    assert_eq!(shell("Set-Content -Path .claude/settings.local.json -Value x"), refused(".claude"));
    assert_eq!(shell("cargo xtask gate structure 2>&1 | grep xtask/src"), None);
    assert_eq!(shell("grep -n mod xtask/src/lib.rs > found.txt"), None);
    assert_eq!(shell("echo x >> crates/core/Cargo.toml"), None);
    assert_eq!(shell("cat AGENTS.md"), None);
    assert_eq!(shell("echo x > Cargo.tomlish"), None);
    assert_eq!(said("PowerShell", &json!({"command": "Remove-Item hooks/pre-commit"})), refused("hooks"));
}

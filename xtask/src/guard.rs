use std::path::Path;

use serde_json::Value;

use crate::seal::SEALED;
use crate::sources::lexical;

pub const GATE_FILE: &str = "a sub-agent does not change the gate's files: report what the gate should do differently";
pub const RESERVED_COMMAND: &str =
    "a sub-agent does not commit, move branches, undo files or sign off proof: the reviewer does";
pub const BLOCKED: u8 = 2;

const WRITERS: &[&str] = &["Edit", "MultiEdit", "NotebookEdit", "Write"];
const SHELLS: &[&str] = &["Bash", "PowerShell"];
const PATHS: &[&str] = &["file_path", "notebook_path"];
const PROOF: &str = "proof";
const RESERVED: &[&str] = &[
    "git commit",
    "git push",
    "git merge",
    "git rebase",
    "git reset",
    "git restore",
    "git stash",
    "git clean",
    "git checkout",
    "git switch",
    "git worktree",
    "xtask seal",
    "xtask attest",
    "xtask adopt",
    "xtask prove",
    "--no-verify",
    "hooksPath",
];

fn plain(path: &Path) -> String {
    lexical(path).to_string_lossy().replace('\\', "/").to_lowercase()
}

fn gated(root: &Path, path: &str) -> bool {
    let named = Path::new(path);
    let full = if named.is_absolute() { named.to_path_buf() } else { root.join(named) };
    let (root, full) = (plain(root), plain(&full));
    let Some(inner) = full.strip_prefix(&root).and_then(|rest| rest.strip_prefix('/')) else { return false };
    let holds = |top: &str| {
        let top = top.to_lowercase();
        inner == top || inner.strip_prefix(&top).is_some_and(|rest| rest.starts_with('/'))
    };
    SEALED.iter().any(|top| holds(top)) || holds(PROOF)
}

#[must_use]
pub fn refusal(root: &Path, call: &str) -> Option<String> {
    let call: Value = serde_json::from_str(call).ok()?;
    call.get("agent_id").filter(|agent| !agent.is_null())?;
    let tool = call.get("tool_name").and_then(Value::as_str)?;
    let input = call.get("tool_input")?;
    if WRITERS.contains(&tool) {
        let path = PATHS.iter().find_map(|key| input.get(key).and_then(Value::as_str))?;
        return gated(root, path).then(|| format!("{path}: {GATE_FILE}"));
    }
    if SHELLS.contains(&tool) {
        let command = input.get("command").and_then(Value::as_str)?;
        let reserved = RESERVED.iter().find(|phrase| command.contains(**phrase))?;
        return Some(format!("{reserved}: {RESERVED_COMMAND}"));
    }
    None
}

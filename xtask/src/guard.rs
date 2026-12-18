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
const WRITING: &[&str] = &[
    "sed -i",
    "tee ",
    "mv ",
    "cp ",
    "rm ",
    "touch ",
    "truncate ",
    "chmod ",
    "dd ",
    "set-content",
    "add-content",
    "out-file",
    "remove-item",
    "move-item",
    "copy-item",
    "new-item",
    "rename-item",
    "clear-content",
];
const BOUNDARIES: &[char] = &[' ', '"', '\'', '=', '>', '(', '\t'];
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
    "xtask api",
    "xtask sign",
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
        if let Some(reserved) = RESERVED.iter().find(|phrase| command.contains(**phrase)) {
            return Some(format!("{reserved}: {RESERVED_COMMAND}"));
        }
        return written_by_shell(root, command).map(|top| format!("{top}: {GATE_FILE}"));
    }
    None
}

fn spoken(root: &Path, command: &str) -> String {
    let root = format!("{}/", plain(root));
    let command = format!(" {}", command.replace('\\', "/").to_lowercase());
    command.replace(&root, " ")
}

fn places(command: &str, top: &str) -> Vec<usize> {
    let file = top.trim_start_matches('.').contains('.');
    let named = if file { top.to_lowercase() } else { format!("{}/", top.to_lowercase()) };
    let found = command.match_indices(&named).map(|(at, _)| at);
    let bounded = |at: &usize| {
        command.get(..*at).and_then(|before| before.chars().last()).is_some_and(|last| BOUNDARIES.contains(&last))
    };
    let whole = |at: &usize| {
        !file
            || command
                .get(at.saturating_add(named.len())..)
                .and_then(|after| after.chars().next())
                .is_none_or(|next| !next.is_alphanumeric() && next != '.')
    };
    found.filter(bounded).filter(whole).collect()
}

fn redirected(command: &str, at: usize) -> bool {
    let before = command.get(..at).unwrap_or_default().trim_end_matches([' ', '"', '\'']);
    before.ends_with('>')
}

fn written_by_shell(root: &Path, command: &str) -> Option<String> {
    let spoken = spoken(root, command);
    let writes = WRITING.iter().any(|verb| spoken.contains(verb));
    let tops = SEALED.iter().copied().chain([PROOF]);
    let touched = |top: &str| places(&spoken, top).into_iter().any(|at| writes || redirected(&spoken, at));
    tops.into_iter().find(|top| touched(top)).map(str::to_owned)
}

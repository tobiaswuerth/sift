use std::path::Path;

use serde_json::Value;

use crate::grounds::{Grounds, plain};
use crate::seal::SEALED;
use crate::shell::outside;

pub const GATE_FILE: &str = "a sub-agent does not change the gate's files: report what the gate should do differently, \
                             and keep files of your own in the scratch folder, by their full path";
pub const RESERVED_COMMAND: &str =
    "a sub-agent does not commit, move branches, undo files or sign off proof: the reviewer does";
pub const UNREAD: &str = "the guard cannot read this tool call, so it refuses it";
pub const BLOCKED: u8 = 2;

const READERS: &[&str] = &["Read", "Grep", "Glob", "LS", "NotebookRead", "ToolSearch", "WebFetch", "WebSearch"];
const PATHS: &[&str] = &["file_path", "notebook_path", "path"];
const GUARDED: &[&str] = &["proof", ".git"];
const SEPARATORS: &[char] = &[' ', '\t', '\n', '\r', ';', '|', '&', '(', ')', '<', '>', '=', ',', '{', '}'];
const QUOTES: &[char] = &['"', '\'', '`'];
const WRITING: &[&str] = &[
    "tee",
    "mv",
    "cp",
    "rm",
    "rmdir",
    "mkdir",
    "touch",
    "truncate",
    "chmod",
    "dd",
    "install",
    "ln",
    "rsync",
    "patch",
    "python",
    "python3",
    "py",
    "node",
    "ruby",
    "pwsh",
    "powershell",
    "cmd",
    "sh",
    "bash",
    "set-content",
    "add-content",
    "out-file",
    "remove-item",
    "move-item",
    "copy-item",
    "new-item",
    "rename-item",
    "clear-content",
    "sc",
    "ac",
    "ni",
    "md",
    "copy",
    "cpi",
    "move",
    "mi",
    "ren",
    "rni",
    "del",
    "erase",
    "ri",
    "rd",
    "clc",
    "tee-object",
    "expand-archive",
    "compress-archive",
    "export-csv",
    "export-clixml",
    "invoke-webrequest",
    "iwr",
    "invoke-restmethod",
    "irm",
    "robocopy",
    "xcopy",
    "curl",
    "wget",
    "tar",
    "unzip",
    "gzip",
    "sponge",
    "scp",
    "rustfmt",
];
const WRITING_CALLS: &[&str] = &["[io.file]", "writealltext", "writeallbytes", "appendalltext", "[system.io.file]"];
const GIT_READING: &[&str] = &[
    "status",
    "diff",
    "log",
    "show",
    "blame",
    "grep",
    "ls-files",
    "ls-tree",
    "rev-parse",
    "cat-file",
    "describe",
    "shortlog",
];
const GIT_OPTIONS_WITH_VALUE: &[&str] = &["-c", "-C", "--git-dir", "--work-tree", "--namespace", "--exec-path"];
const GIT_WRITING_OPTIONS: &[&str] = &["--output", "--ext-diff", "--open-files-in-pager", "--refresh"];
const GREP_PAGER: &str = "-o";
const GIT_PROGRAMS: &[&str] = &["git", "git.exe", "git.cmd"];
const GIT_DASHED: &str = "git-";
const GIT_VARIABLES: &str = "git_";
const ENVIRONMENT: &str = "$env:";
const GIT_ENVIRONMENT: &str = "git environment";
const CONFIG_READING: &[&str] = &["--get", "--get-all", "--get-regexp", "--list", "-l"];
const BRANCH_READING: &[&str] = &["--list", "--show-current", "-a", "-v", "-vv", "-r", "--contains", "--merged"];
const RESERVED_XTASK: &[&str] = &["seal", "api", "sign", "attest", "adopt", "prove"];
const EDITORS: &[&str] = &["sed", "perl"];
pub const WORKTREES: &str = ".claude/worktrees/";

fn inside(inner: &str) -> Option<&'static str> {
    let worktree = inner.strip_prefix(WORKTREES).and_then(|rest| rest.split_once('/'));
    let inner = worktree.map_or(inner, |(_, own)| own);
    let tops = SEALED.iter().chain(GUARDED);
    let holds = |top: &&&str| {
        let top = top.to_lowercase();
        inner == top || inner.strip_prefix(&top).is_some_and(|rest| rest.starts_with('/'))
    };
    tops.into_iter().find(holds).copied()
}

fn gated(root: &Path, path: &str) -> Option<&'static str> {
    let written = path.replace('\\', "/").to_lowercase();
    let unprefixed = written.trim_start_matches("//?/");
    let canonical = plain(root);
    let spelled = roots(root).into_iter().find_map(|prefix| unprefixed.strip_prefix(&prefix).map(str::to_owned));
    let rooted = spelled.map_or_else(|| unprefixed.to_owned(), |rest| format!("{canonical}{rest}"));
    let named = Path::new(&rooted);
    let full = if named.is_absolute() { named.to_path_buf() } else { root.join(named) };
    let (root, full) = (plain(root), plain(&full));
    full.strip_prefix(&root).and_then(|rest| rest.strip_prefix('/')).and_then(inside)
}

fn roots(root: &Path) -> Vec<String> {
    let root = plain(root);
    let mut found = vec![root.clone()];
    if let Some((drive, rest)) = root.split_once(":/") {
        found.extend([
            format!("/{drive}/{rest}"),
            format!("/mnt/{drive}/{rest}"),
            format!("/cygdrive/{drive}/{rest}"),
            format!("//./{drive}:/{rest}"),
            format!("//localhost/{drive}$/{rest}"),
            format!("//127.0.0.1/{drive}$/{rest}"),
            format!("unc/localhost/{drive}$/{rest}"),
            format!("unc/127.0.0.1/{drive}$/{rest}"),
        ]);
    }
    found.sort_by_key(|prefix| std::cmp::Reverse(prefix.len()));
    found
}

fn spoken(root: &Path, command: &str) -> String {
    let mut spoken = command.replace('\\', "/").to_lowercase().replace("//?/", "").replace(QUOTES, "");
    for prefix in roots(root) {
        spoken = spoken.replace(&format!("{prefix}/"), " ").replace(&prefix, " ");
    }
    spoken
}

fn words(spoken: &str) -> Vec<&str> {
    spoken.split(SEPARATORS).filter(|word| !word.is_empty()).collect()
}

fn mentioned(word: &str) -> Option<&'static str> {
    inside(&plain(Path::new(word.trim_start_matches("./"))))
}

enum Git<'w> {
    Absent,
    Refused(String),
    Called { command: &'w str, arguments: Vec<&'w str> },
}

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

fn dashed(word: &str) -> Option<&str> {
    program(word).strip_prefix(GIT_DASHED).filter(|command| !command.is_empty() && !command.contains('.'))
}

fn git_call<'w>(words: &[&'w str]) -> Git<'w> {
    let git = |word: &&str| GIT_PROGRAMS.contains(&program(word)) || dashed(word).is_some();
    let Some(at) = words.iter().position(git) else { return Git::Absent };
    let rest = words.get(at.saturating_add(1)..).unwrap_or_default();
    if let Some(command) = words.get(at).and_then(|word| dashed(word)) {
        return Git::Called { command, arguments: rest.to_vec() };
    }
    for (index, word) in rest.iter().enumerate() {
        if GIT_OPTIONS_WITH_VALUE.contains(word) {
            return Git::Refused(format!("git {word}"));
        }
        if !word.starts_with('-') {
            let arguments = rest.get(index.saturating_add(1)..).unwrap_or_default().to_vec();
            return Git::Called { command: word, arguments };
        }
    }
    Git::Absent
}

fn reading(command: &str, arguments: &[&str]) -> bool {
    GIT_READING.contains(&command)
        || (command == "config" && arguments.first().is_some_and(|argument| CONFIG_READING.contains(argument)))
        || (command == "branch" && arguments.iter().all(|argument| BRANCH_READING.contains(argument)))
}

fn writing_option(command: &str, arguments: &[&str]) -> Option<&'static str> {
    arguments.iter().find_map(|argument| {
        if argument.starts_with("--") {
            let named = argument.len() > 2;
            return GIT_WRITING_OPTIONS.iter().find(|option| named && option.starts_with(argument)).copied();
        }
        let paged = command == "grep" && argument.starts_with('-') && argument.contains('o');
        paged.then_some(GREP_PAGER)
    })
}

fn git_refusal(words: &[&str]) -> Option<String> {
    let call = git_call(words);
    let set = |word: &&str| word.trim_start_matches(ENVIRONMENT).starts_with(GIT_VARIABLES);
    if !matches!(call, Git::Absent) && words.iter().any(set) {
        return Some(GIT_ENVIRONMENT.to_owned());
    }
    match call {
        Git::Absent => None,
        Git::Refused(said) => Some(said),
        Git::Called { command, arguments } if reading(command, &arguments) => writing_option(command, &arguments)
            .map(|option| format!("git {option}"))
            .or_else(|| git_refusal(&arguments)),
        Git::Called { command, .. } => Some(format!("git {command}")),
    }
}

fn xtask_refusal(words: &[&str]) -> Option<String> {
    let called = words.iter().any(|word| *word == "xtask" || word.ends_with("/xtask") || word.ends_with("/xtask.exe"));
    let reserved = words.iter().find(|word| RESERVED_XTASK.contains(word))?;
    called.then(|| format!("xtask {reserved}"))
}

fn written(spoken: &str, words: &[&str]) -> Option<&'static str> {
    let redirected = spoken.split('>').skip(1).filter_map(|after| words_after(after).first().copied());
    if let Some(top) = redirected.into_iter().find_map(mentioned) {
        return Some(top);
    }
    let edits = words.iter().any(|word| EDITORS.contains(word)) && words.iter().any(|word| in_place(word));
    let writes = edits
        || words.iter().any(|word| WRITING.contains(word))
        || WRITING_CALLS.iter().any(|call| spoken.contains(call));
    let moved =
        words.windows(2).any(|pair| matches!(pair, [first, second] if *first == "cd" && mentioned(second).is_some()));
    let alias = |index: usize| index > 0 && words.get(index.saturating_sub(1)) == Some(&"cargo");
    let touched = words.iter().enumerate().filter(|(index, _)| !alias(*index)).find_map(|(_, word)| mentioned(word));
    let redirects = spoken.contains('>');
    touched.filter(|_| writes || (moved && redirects))
}

fn in_place(word: &str) -> bool {
    word == "--in-place"
        || word.starts_with("--in-place=")
        || (word.starts_with('-') && !word.starts_with("--") && word.contains('i'))
}

fn words_after(text: &str) -> Vec<&str> {
    words(text.trim_start_matches(['>', '&', '|']))
}

fn shell_refusal(root: &Path, command: &str) -> Option<String> {
    let spoken = spoken(root, command);
    let said = words(&spoken);
    if let Some(reserved) = git_refusal(&said).or_else(|| xtask_refusal(&said)) {
        return Some(format!("{reserved}: {RESERVED_COMMAND}"));
    }
    written(&spoken, &said).map(|top| format!("{top}: {GATE_FILE}"))
}

#[must_use]
pub fn refusal(grounds: &Grounds, call: &str) -> Option<String> {
    let Ok(call) = serde_json::from_str::<Value>(call) else { return Some(UNREAD.to_owned()) };
    call.get("agent_id").filter(|agent| !agent.is_null())?;
    let Some(tool) = call.get("tool_name").and_then(Value::as_str) else { return Some(UNREAD.to_owned()) };
    let input = call.get("tool_input")?;
    let command = input.get("command").and_then(Value::as_str).unwrap_or_default();
    if let Some(refused) = grounds.trees.iter().find_map(|tree| shell_refusal(tree, command)) {
        return Some(refused);
    }
    let stand = call.get("cwd").and_then(Value::as_str);
    if let Some(strayed) = outside(grounds, stand, command) {
        return Some(grounds.told(&strayed));
    }
    if READERS.contains(&tool) {
        return None;
    }
    PATHS.iter().filter_map(|key| input.get(key).and_then(Value::as_str)).find_map(|path| {
        let held = grounds.trees.iter().find_map(|tree| gated(tree, path));
        let gate = held.map(|top| format!("{path}: {top}: {GATE_FILE}"));
        gate.or_else(|| (!grounds.hold(stand, path)).then(|| grounds.told(path)))
    })
}

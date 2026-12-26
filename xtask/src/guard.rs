use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::grounds::{Extent, Grounds, Ruling};
use crate::inners::ShellText;
use crate::places::placed;
use crate::signs::Tongue;
use crate::standings::Standing;
use crate::walks::{Refused, Walk};

pub const GATE_FILE: &str = "a sub-agent does not change the gate's files: report what the gate should do differently, \
                             and keep files of your own in the scratch folder, by their full path";
pub const RESERVED_COMMAND: &str =
    "a sub-agent does not commit, move branches, undo files or sign off proof: the reviewer does";
pub const UNREAD: &str = "the guard cannot read this tool call, so it refuses it";
pub const UNKNOWN_TOOL: &str = "the guard does not know this tool, so a sub-agent does not use it: read, write and run \
                                with the tools for files and the shell, or report what you need";
pub const BLOCKED: u8 = 2;
pub const JUDGING_TIME: Duration = Duration::from_secs(5);

const READERS: &[&str] = &[
    "Read",
    "Grep",
    "Glob",
    "LS",
    "NotebookRead",
    "ToolSearch",
    "WebFetch",
    "WebSearch",
    "Agent",
    "Task",
    "TaskCreate",
    "TaskGet",
    "TaskList",
    "TaskOutput",
    "TaskStop",
    "TaskUpdate",
    "TodoWrite",
    "BashOutput",
    "KillShell",
    "ListAgents",
    "ReportFindings",
    "SendMessage",
    "Skill",
    "StructuredOutput",
    "SubagentHandback",
    "mcp__terminal__list_terminal_tabs",
    "mcp__terminal__open_terminal_tab",
    "mcp__terminal__read_terminal",
    "mcp__terminal__stop_terminal_tab",
    "mcp__sift__collections",
    "mcp__sift__get",
    "mcp__sift__related",
    "mcp__sift__search",
];
const POWERSHELL: &str = "PowerShell";
const TERMINAL: &str = "mcp__terminal__run_in_terminal";
const DOERS: &[&str] = &["Bash", POWERSHELL, "Monitor", TERMINAL, "Write", "Edit", "MultiEdit", "NotebookEdit"];
const COMMAND: &str = "command";
const STAND: &str = "cwd";
const TAB: &str = "tab_id";
const TAB_FOLDER: &str = "//the folder of a terminal's tab";
const PATHS: &[&str] = &["file_path", "notebook_path", "path"];

fn told(grounds: &Grounds, refused: Refused) -> String {
    match refused {
        Refused::Gate(top) => format!("{top}: {GATE_FILE}"),
        Refused::Reserved(what) => format!("{what}: {RESERVED_COMMAND}"),
        Refused::Outside(word) => grounds.told(&word),
        Refused::Unread => UNREAD.to_owned(),
    }
}

fn unread(input: &Map<String, Value>) -> bool {
    [COMMAND, STAND]
        .iter()
        .chain(PATHS)
        .filter_map(|key| input.get(*key))
        .any(|value| !(value.is_string() || value.is_null()))
}

fn stood(input: &Map<String, Value>, stand: &str) -> String {
    if input.get(TAB).is_some_and(|tab| !tab.is_null()) {
        return TAB_FOLDER.to_owned();
    }
    input.get(STAND).and_then(Value::as_str).map_or_else(|| stand.to_owned(), |folder| placed(stand, folder))
}

fn written(grounds: &Grounds, stand: &str, path: &str) -> Option<String> {
    match grounds.ruled(&placed(stand, path), Extent::Alone) {
        Ruling::Free => None,
        Ruling::Held(top) => Some(format!("{path}: {top}: {GATE_FILE}")),
        Ruling::Outside => Some(grounds.told(path)),
    }
}

#[must_use]
pub fn of_the_main_session(call: &str) -> bool {
    let read = serde_json::from_str::<Value>(call);
    read.is_ok_and(|read| read.is_object() && read.get("agent_id").is_none_or(Value::is_null))
}

#[must_use]
pub fn refusal(grounds: &Grounds, call: &str) -> Option<String> {
    if of_the_main_session(call) {
        return None;
    }
    let Ok(Value::Object(call)) = serde_json::from_str::<Value>(call) else { return Some(UNREAD.to_owned()) };
    let Some(tool) = call.get("tool_name").and_then(Value::as_str) else { return Some(UNREAD.to_owned()) };
    let nothing = Map::new();
    let input = call.get("tool_input").and_then(Value::as_object).unwrap_or(&nothing);
    if unread(input) {
        return Some(UNREAD.to_owned());
    }
    let root = grounds.trees.first().map_or_default(|tree| tree.to_string_lossy().into_owned());
    let stand = stood(input, call.get(STAND).and_then(Value::as_str).unwrap_or(&root));
    let tongue = if [POWERSHELL, TERMINAL].contains(&tool) { Tongue::PowerShell } else { Tongue::Posix };
    let text = input.get(COMMAND).and_then(Value::as_str).unwrap_or_default().to_owned();
    let standing = Standing::new(root, Some(stand.clone()));
    if let Some(refused) = Walk::new(grounds, standing).text(&ShellText { text, tongue }) {
        return Some(told(grounds, refused));
    }
    if READERS.contains(&tool) {
        return None;
    }
    let mut paths = PATHS.iter().filter_map(|key| input.get(*key).and_then(Value::as_str));
    let unknown = (!DOERS.contains(&tool)).then(|| format!("{tool}: {UNKNOWN_TOOL}"));
    paths.find_map(|path| written(grounds, &stand, path)).or(unknown)
}

#[must_use]
pub fn answered(judge: impl FnOnce() -> Option<String> + Send + 'static, patience: Duration) -> Option<String> {
    let (tell, told) = sync_channel(1);
    let _judging = thread::Builder::new().spawn(move || tell.send(judge()));
    told.recv_timeout(patience).unwrap_or_else(|_silent| Some(UNREAD.to_owned()))
}

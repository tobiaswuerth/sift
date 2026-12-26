use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::grounds::{Grounds, Ruling};
use crate::inners::ShellText;
use crate::places::placed;
use crate::signs::Tongue;
use crate::walks::{Refused, Walk};

pub const GATE_FILE: &str = "a sub-agent does not change the gate's files: report what the gate should do differently, \
                             and keep files of your own in the scratch folder, by their full path";
pub const RESERVED_COMMAND: &str =
    "a sub-agent does not commit, move branches, undo files or sign off proof: the reviewer does";
pub const UNREAD: &str = "the guard cannot read this tool call, so it refuses it: write the command plainly, one \
                          command a line, with its quotes and brackets closed and no coded letters, or put the script \
                          in a file of its own in the scratch folder and start that";
pub const UNKNOWN_TOOL: &str = "the guard does not know this tool, so a sub-agent does not use it: read, write and run \
                                with the tools for files and the shell, or report what you need";
pub const BEFORE: &str = "PreToolUse";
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
const DOERS: &[&str] = &["Bash", POWERSHELL, "Monitor", TERMINAL];
const WRITERS: &[&str] = &["Write", "Edit", "MultiEdit", "NotebookEdit"];
const COMMAND: &str = "command";
const STAND: &str = "cwd";
const PATHS: &[&str] = &["file_path", "notebook_path", "path"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Passed,
    Refused(String),
    Told(String),
}

pub struct ToolCall {
    pub tool: String,
    pub agent: String,
    pub id: Option<String>,
    pub event: String,
    pub input: Map<String, Value>,
    pub stand: Option<String>,
}

fn unread(input: &Map<String, Value>) -> bool {
    [COMMAND, STAND]
        .iter()
        .chain(PATHS)
        .filter_map(|key| input.get(*key))
        .any(|value| !(value.is_string() || value.is_null()))
}

fn written(grounds: &Grounds, stand: &str, path: &str) -> Option<String> {
    match grounds.ruled(&placed(stand, path)) {
        Ruling::Free => None,
        Ruling::Held(top) => Some(format!("{path}: {top}: {GATE_FILE}")),
        Ruling::Outside => Some(grounds.told(path)),
    }
}

impl ToolCall {
    #[must_use]
    pub fn read(call: &str) -> Option<Self> {
        let Ok(Value::Object(call)) = serde_json::from_str::<Value>(call) else { return None };
        let said = |key: &str| call.get(key).and_then(Value::as_str).map(str::to_owned);
        let input = call.get("tool_input").and_then(Value::as_object).cloned().unwrap_or_default();
        let agent = said("agent_id").or_else(|| call.get("agent_id").map(Value::to_string)).unwrap_or_default();
        let event = said("hook_event_name").unwrap_or_else(|| BEFORE.to_owned());
        let (tool, id, stand) = (said("tool_name")?, said("tool_use_id"), said(STAND));
        (!unread(&input)).then_some(Self { tool, agent, id, event, input, stand })
    }

    #[must_use]
    pub fn writes(&self) -> bool {
        !READERS.contains(&self.tool.as_str())
    }

    fn named(&self) -> impl Iterator<Item = &str> {
        PATHS.iter().filter_map(|key| self.input.get(*key).and_then(Value::as_str))
    }

    fn standing(&self, grounds: &Grounds) -> String {
        let root = || grounds.trees.first().map_or_default(|tree| tree.to_string_lossy().into_owned());
        self.stand.clone().unwrap_or_else(root)
    }

    #[must_use]
    pub fn files(&self, grounds: &Grounds) -> Option<Vec<String>> {
        let stand = self.standing(grounds);
        WRITERS.contains(&self.tool.as_str()).then(|| self.named().map(|path| placed(&stand, path)).collect())
    }

    fn commanded(&self) -> Option<String> {
        let tongue =
            if [POWERSHELL, TERMINAL].contains(&self.tool.as_str()) { Tongue::PowerShell } else { Tongue::Posix };
        let text = self.input.get(COMMAND).and_then(Value::as_str).unwrap_or_default().to_owned();
        Walk::default().text(&ShellText { text, tongue }).map(|refused| match refused {
            Refused::Reserved(what) => format!("{what}: {RESERVED_COMMAND}"),
            Refused::Unread => UNREAD.to_owned(),
        })
    }

    #[must_use]
    pub fn refused(&self, grounds: &Grounds) -> Option<String> {
        if !self.writes() {
            return None;
        }
        if !DOERS.iter().chain(WRITERS).any(|tool| *tool == self.tool) {
            return Some(format!("{}: {UNKNOWN_TOOL}", self.tool));
        }
        let stand = self.standing(grounds);
        self.named().find_map(|path| written(grounds, &stand, path)).or_else(|| self.commanded())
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
    ToolCall::read(call).map_or_else(|| Some(UNREAD.to_owned()), |call| call.refused(grounds))
}

#[must_use]
pub fn answered(judge: impl FnOnce() -> Answer + Send + 'static, patience: Duration) -> Option<Answer> {
    let (tell, told) = sync_channel(1);
    let _judging = thread::Builder::new().spawn(move || tell.send(judge()));
    told.recv_timeout(patience).ok()
}

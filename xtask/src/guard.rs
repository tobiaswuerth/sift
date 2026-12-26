use std::sync::mpsc::sync_channel;
use std::thread;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::fields::fields;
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
const AGENT: &str = "agent_id";
const NOTHING: &str = "null";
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

fn asked(input: &str) -> Option<Map<String, Value>> {
    let mut asked = Map::new();
    if !input.starts_with('{') {
        return Some(asked);
    }
    let said = fields(input)?;
    for key in [COMMAND, STAND].iter().chain(PATHS) {
        let Some(raw) = said.get(*key) else { continue };
        let Ok(value @ (Value::String(_) | Value::Null)) = serde_json::from_str(raw) else { return None };
        asked.insert((*key).to_owned(), value);
    }
    Some(asked)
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
        let call = fields(call)?;
        let mut said = Map::new();
        for key in ["tool_name", AGENT, "tool_use_id", "hook_event_name", STAND] {
            let Ok(value) = serde_json::from_str::<Value>(call.get(key).unwrap_or(&NOTHING)) else { return None };
            said.insert(key.to_owned(), value);
        }
        let input = asked(call.get("tool_input").unwrap_or(&NOTHING))?;
        let said = |key: &str| said.get(key).and_then(Value::as_str).map(str::to_owned);
        let agent = said(AGENT).or_else(|| call.get(AGENT).map(|raw| (*raw).to_owned())).unwrap_or_default();
        let event = said("hook_event_name").unwrap_or_else(|| BEFORE.to_owned());
        let (tool, id, stand) = (said("tool_name")?, said("tool_use_id"), said(STAND));
        Some(Self { tool, agent, id, event, input, stand })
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
    fields(call).is_some_and(|said| said.get(AGENT).is_none_or(|agent| *agent == NOTHING))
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

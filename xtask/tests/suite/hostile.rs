use std::time::Duration;

use serde_json::json;
use xtask::guard::{self, Answer, UNREAD};

use crate::guard::gate;
use crate::seeded::Seeded;
use crate::walks::{grounds, ran_by};

const ROUNDS: u32 = 600;
const LONGEST: usize = 14;
const TOOLS: [&str; 3] = ["Bash", "PowerShell", "Monitor"];
const PIECES: &[&str] = &[
    " ",
    " ",
    " ",
    "\n",
    "\t",
    "\r\n",
    ";",
    "|",
    "||",
    "&",
    "&&",
    "(",
    ")",
    "$(",
    "`",
    "{",
    "}",
    "{}",
    "\"",
    "'",
    "\\",
    "#",
    ">",
    ">>",
    ">&",
    "2>&1",
    "<",
    "<<EOF",
    "<<<",
    "\nEOF\n",
    "@'\n",
    "\n'@",
    "$",
    "${",
    "%",
    "~",
    "*",
    "?",
    "[",
    "]",
    ",",
    "=",
    "--",
    "-",
    "-c",
    "-exec",
    "-Path:",
    "rm",
    "cd",
    "pushd",
    "popd",
    "cp",
    "mv",
    "find",
    "xargs",
    "eval",
    "bash",
    "powershell",
    "python",
    "git",
    "cargo",
    "xtask",
    "sed",
    "tar",
    "echo",
    "docs/a.md",
    "..",
    ".",
    "//",
    "proof",
    "é",
    "\u{0}",
    "\u{202e}",
    "[IO.File]::Delete",
    "EOF",
    "do",
    "if",
    "$x",
    "=",
];

pub(crate) fn drawn(seeded: &mut Seeded, pieces: &[&str]) -> String {
    (0..seeded.below(LONGEST)).map(|_| seeded.picked(pieces)).collect()
}

#[test]
fn hostile_tool_calls_are_judged_or_refused() {
    let mut seeded = Seeded::new(20_261_226);
    let hiding = (0..ROUNDS).map(|_| format!("{}\nls\nls\ngit push", drawn(&mut seeded, PIECES)));
    let commands: Vec<String> = hiding.collect();
    for tool in TOOLS {
        let passed: Vec<&String> = commands.iter().filter(|command| ran_by(tool, command).is_none()).collect();
        assert_eq!(passed, Vec::<&String>::new(), "{tool}");
    }
}

#[test]
fn whatever_a_quoted_text_says_is_no_command() {
    let mut seeded = Seeded::new(20_261_227);
    let quotable: Vec<&str> = PIECES.iter().copied().filter(|piece| !piece.contains('\'')).collect();
    for _ in 0..ROUNDS {
        let text = drawn(&mut seeded, &quotable);
        for tool in TOOLS {
            for command in [format!("echo '{text}'"), format!("grep -rn '{text}' docs xtask | head -3")] {
                assert_eq!(ran_by(tool, &command), None, "{tool}: {command:?}");
            }
        }
    }
}

#[test]
fn a_call_that_is_cut_short_or_holds_another_kind_of_value_is_refused() {
    let call = json!({"agent_id": "a", "tool_name": "Bash", "tool_input": {"command": "rm proof/seal"}}).to_string();
    for (end, _) in call.char_indices() {
        let cut = call.get(..end).unwrap_or_default();
        assert_eq!(guard::refusal(&grounds(), cut), Some(UNREAD.to_owned()), "{cut}");
    }
    for unread in [
        json!(["agent_id"]),
        json!(5),
        json!({"agent_id": "a", "tool_name": 5, "tool_input": {}}),
        json!({"agent_id": "a", "tool_name": "Bash", "tool_input": {"command": ["rm", "proof/seal"]}}),
        json!({"agent_id": "a", "tool_name": "Write", "tool_input": {"file_path": {"to": "proof/seal"}}}),
    ] {
        assert_eq!(guard::refusal(&grounds(), &unread.to_string()), Some(UNREAD.to_owned()), "{unread}");
    }
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(guard::refusal(&grounds(), &deep), Some(UNREAD.to_owned()));
}

#[test]
fn a_judgement_that_breaks_off_or_takes_too_long_is_a_refusal() {
    let patient = Duration::from_hours(1);
    let (hold, signal) = std::sync::mpsc::sync_channel::<String>(0);
    let silent = move || signal.recv().map_or(Answer::Passed, Answer::Refused);
    assert_eq!(guard::answered(silent, Duration::from_millis(1)), None);
    drop(hold);
    let broken = || -> Answer { std::panic::resume_unwind(Box::new("a made-up fault of the guard")) };
    assert_eq!(guard::answered(broken, patient), None);
    assert_eq!(guard::answered(|| Answer::Passed, patient), Some(Answer::Passed));
    assert_eq!(guard::answered(|| Answer::Refused(gate("proof")), patient), Some(Answer::Refused(gate("proof"))));
    assert!(
        guard::JUDGING_TIME < Duration::from_secs(xtask::posted::HOOK_SECONDS),
        "the hook gives the guard its time"
    );
}

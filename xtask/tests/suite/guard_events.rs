use serde_json::{Value, json};
use xtask::events::{self, Station};
use xtask::fields::fields;
use xtask::guard::{Answer, GATE_FILE, UNREAD, of_the_main_session};

use crate::Tested;
use crate::guard_after::{Repository, changed};
use crate::seeded::Seeded;

const DEEP: usize = 130;
const LONG: usize = 1 << 20;

fn odd() -> [String; 6] {
    [
        r#""cut \ud83d""#.to_owned(),
        r#"{"stdout": "\udc00", "agent_id": null, "tool_name": "Read"}"#.to_owned(),
        format!("{}{}", "[".repeat(DEEP), "]".repeat(DEEP)),
        format!("{}1{}", r#"{"a": "#.repeat(DEEP), "}".repeat(DEEP)),
        r#"["\"}]", "\\", {"tool_use_id": "9\\\""}, 1e400, true]"#.to_owned(),
        format!("\"{}\"", "a long line\\n".repeat(LONG)),
    ]
}

fn told(own: &Repository, call: &str) -> Answer {
    let root = own.path("one");
    events::answer(&Station { root: &root, temp: own.folder.path().join("temp"), clock: &own.clock }, call)
}

fn spelled(own: &Repository, agent: Option<&str>, event: &str, rest: &str) -> String {
    let stand = json!(own.path("one"));
    let named = agent.map_or_default(|agent| format!("\"agent_id\": {agent}, "));
    format!("{{{named}\"cwd\": {stand}, \"hook_event_name\": \"{event}\", \"tool_use_id\": \"1\", {rest}}}")
}

fn answered(own: &Repository, agent: Option<&str>, response: &str) -> Answer {
    let rest = format!(r#""tool_response": {response}, "tool_name": "Bash", "tool_input": {{"command": "ls"}}"#);
    told(own, &spelled(own, agent, "PostToolUse", &rest))
}

#[test]
fn whatever_a_tool_answered_the_files_are_compared_after_its_call() -> Tested {
    for response in odd() {
        let own = Repository::new()?;
        let shown = response.get(..12).unwrap_or(&response);
        assert_eq!(own.begun("a", "1"), Answer::Passed);
        own.put("one/AGENTS.md", "changed")?;
        assert_eq!(answered(&own, Some("\"a\""), &response), changed(&own.place("one/AGENTS.md")), "{shown}");
        let beside = Repository::new()?;
        assert_eq!(
            (beside.begun("b", "2"), beside.ran(None, "1", "PreToolUse", "ls")),
            (Answer::Passed, Answer::Passed)
        );
        beside.put("one/AGENTS.md", "by the reviewer")?;
        assert_eq!(answered(&beside, None, &response), Answer::Passed, "{shown}");
        assert_eq!(beside.ended("b", "2"), Answer::Passed, "{shown}");
    }
    Ok(())
}

fn assert_only_the_path_is_judged(key: &str, path: &str, answer: &Answer) -> Tested {
    let own = Repository::new()?;
    for content in odd() {
        let shown = content.get(..12).unwrap_or(&content);
        let rest = format!(r#""tool_input": {{"{key}": {content}, "file_path": "{path}"}}, "tool_name": "Write""#);
        assert_eq!(&told(&own, &spelled(&own, Some("\"a\""), "PreToolUse", &rest)), answer, "{shown}");
        assert_eq!(told(&own, &spelled(&own, None, "PreToolUse", &rest)), Answer::Passed, "{shown}");
    }
    Ok(())
}

#[test]
fn whatever_a_call_writes_only_its_path_is_judged_before_it() -> Tested {
    assert_only_the_path_is_judged("content", "docs/new.md", &Answer::Passed)
}

#[test]
fn whatever_a_call_puts_in_the_place_of_a_text_only_its_path_is_judged_before_it() -> Tested {
    assert_only_the_path_is_judged(
        "new_string",
        "proof/seal",
        &Answer::Refused(format!("proof/seal: proof: {GATE_FILE}")),
    )
}

#[test]
fn a_judged_field_that_cannot_be_read_refuses_a_sub_agent_and_never_the_main_session() -> Tested {
    let own = Repository::new()?;
    let deep = format!("{}{}", "[".repeat(DEEP), "]".repeat(DEEP));
    for rest in [
        r#""tool_name": "Bash", "tool_input": {"command": "ls \ud83d"}"#.to_owned(),
        format!(r#""tool_name": "Bash", "tool_input": {{"command": {deep}}}"#),
        r#""tool_name": "Bash", "tool_input": {"cwd": "\udc00", "command": "ls"}"#.to_owned(),
        r#""tool_name": "Write", "tool_input": {"file_path": "\udc00"}"#.to_owned(),
        r#""tool_name": "Bash", "tool_input": {"command" "ls"}"#.to_owned(),
        r#""tool_name": "Bash\ud83d", "tool_input": {}"#.to_owned(),
        r#""tool_name": , "tool_input": {}"#.to_owned(),
        r#""tool_name": "Bash", "tool_input": {}, "tool_use_id": "\ud83d""#.to_owned(),
        r#""tool_name": "Bash", "tool_input": {}, "cwd": "\ud83d""#.to_owned(),
        r#""tool_name": "Bash", "tool_input": {}, "hook_event_name": "\ud83d""#.to_owned(),
    ] {
        for event in ["PreToolUse", "PostToolUse"] {
            let refused = Answer::Refused(UNREAD.to_owned());
            assert_eq!(told(&own, &spelled(&own, Some("\"a\""), event, &rest)), refused, "{rest}");
            assert_eq!(told(&own, &spelled(&own, None, event, &rest)), Answer::Passed, "{rest}");
        }
    }
    let rest = r#""tool_name": "Bash", "tool_input": {"command": "ls"}"#;
    let lone = spelled(&own, Some(r#""a\ud83d""#), "PreToolUse", rest);
    assert_eq!(told(&own, &lone), Answer::Refused(UNREAD.to_owned()));
    for named in ["agent_id", "'agent_id'"] {
        let bare = spelled(&own, Some("\"a\""), "PreToolUse", rest).replace("\"agent_id\"", named);
        assert_eq!(told(&own, &bare), Answer::Refused(UNREAD.to_owned()), "{bare}");
    }
    Ok(())
}

#[test]
fn who_calls_is_told_by_the_field_of_the_event_itself_however_it_is_spelled() {
    for (call, main) in [
        ("{}", true),
        (" \r\n\t{ } \n", true),
        (r#"{"agent_id": null}"#, true),
        (r#"{"agent_id" : null , "a": 1}"#, true),
        (r#"{"tool_input": {"agent_id": "a"}}"#, true),
        (r#"{"a": "\"agent_id\": 1", "b": "}"}"#, true),
        (r#"{"\ud83d": 1}"#, true),
        (r#"{agent_id: "a"}"#, false),
        (r#"{'agent_id': "a"}"#, false),
        ("{\"a\": 1,\u{c}\"agent_id\": \"a\"}", false),
        ("{5: 1}", false),
        (r#"{"agent_id": "a"}"#, false),
        (r#"{"agent_id": "null"}"#, false),
        (r#"{"agent_id": ""}"#, false),
        (r#"{"agent_id": 5}"#, false),
        (r#"{"agent_id":}"#, false),
        (r#"{"agent\u005fid": "a"}"#, false),
        (r#"{"agent_id": null, "agent_id": "a"}"#, false),
        ("", false),
        ("null", false),
        ("[]", false),
        ("\u{feff}{}", false),
        ("{\0}\0", false),
        ("{} {}", false),
        (r#"{"a": 1} {"b": 2}"#, false),
        (r#"{"a": 1}}"#, false),
        (r#"{"a": 1,}"#, false),
        (r#"{"a": "b" "c"}"#, false),
        (r#"{"a": {"b": 1}"#, false),
        (r#"{"a": [1}"#, false),
        (r#"{"a": "b}"#, false),
        (r#"{"a": "b\"}"#, false),
    ] {
        assert_eq!(of_the_main_session(call), main, "{call:?}");
    }
}

#[test]
fn an_input_that_is_no_object_names_no_file_and_no_command() -> Tested {
    let own = Repository::new()?;
    for input in [Value::Null, json!("rm proof/seal"), json!(["proof/seal"]), json!({})] {
        let rest = format!(r#""tool_name": "Bash", "tool_input": {input}"#);
        assert_eq!(told(&own, &spelled(&own, Some("\"a\""), "PreToolUse", &rest)), Answer::Passed, "{input}");
    }
    Ok(())
}

const VALUES: &[&str] = &[
    "null",
    "true",
    "-1.5e3",
    r#""""#,
    r#""a b""#,
    r#""\\""#,
    r#""\"}, {\"""#,
    r#""é [""#,
    "[]",
    "{}",
    r#"[1, {"a": "]"}, [[]]]"#,
    r#"{ "b" : {"c": "}"} }"#,
];
const ROUNDS: u32 = 300;

#[test]
fn the_fields_of_an_object_are_those_the_whole_reader_finds() -> Tested {
    let mut seeded = Seeded::new(20_261_228);
    for _ in 0..ROUNDS {
        let mut listed = Vec::new();
        for _ in 0..seeded.below(6) {
            let [before, between, after] = [(); 3].map(|()| seeded.picked(&["", " ", "\r\n\t"]));
            let name = seeded.picked(&["a", "b c", "\\u0061", "\\\\", "é", "}"]);
            listed.push(format!("{before}\"{name}\"{between}:{between}{}{after}", seeded.picked(VALUES)));
        }
        let text = format!("{{{}}}", listed.join(","));
        let whole: std::collections::BTreeMap<String, Value> = serde_json::from_str(&text)?;
        let mut found = std::collections::BTreeMap::new();
        for (name, raw) in fields(&text).ok_or("the object is read")? {
            found.insert(name, serde_json::from_str::<Value>(raw)?);
        }
        assert_eq!(found, whole, "{text}");
        for (end, _) in text.char_indices() {
            assert_eq!(fields(text.get(..end).unwrap_or_default()), None, "{text:?} cut at {end}");
        }
    }
    Ok(())
}

#[test]
fn a_reading_call_of_the_reviewer_passes_without_a_look_at_the_repository() -> Tested {
    let own = Repository::new()?;
    let station = Station { root: &own.path("nowhere"), temp: own.folder.path().join("temp"), clock: &own.clock };
    let call = spelled(&own, None, "PreToolUse", r#""tool_input": {}, "tool_name": "Read""#);
    assert_eq!(events::answer(&station, &call), Answer::Passed);
    Ok(())
}

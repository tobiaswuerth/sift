use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{Value, json};
use tempfile::{TempDir, tempdir};
use xtask::events::{self, CHANGED_FILES, HOLDING, NEWS, Station, UNLOOKED, UNLOOKED_AFTER, UNNOTED};
use xtask::guard::{Answer, GATE_FILE, UNKNOWN_TOOL, UNREAD};
use xtask::states::key;
use xtask::turns::Clock;

use crate::{Tested, put};

const BEFORE_EVERY_FILE: Duration = Duration::from_hours(490_000);
pub(super) const PROGRAM: &str = if cfg!(windows) { "xtask.exe" } else { "xtask" };
const FILES: &[&str] = &["xtask/src/a.rs", "proof/seal", "proof/ledger/core.txt", "hooks/pre-commit", "AGENTS.md"];

pub(super) type Act = Box<dyn FnOnce() -> io::Result<()>>;

pub(super) struct Acting {
    at: Cell<Duration>,
    pub(super) act: RefCell<Option<Act>>,
}

impl Clock for Acting {
    fn now(&self) -> Duration {
        self.at.get()
    }

    fn rest(&self, span: Duration) {
        self.at.set(self.at.get().saturating_add(span));
        let due = self.act.borrow_mut().take();
        assert!(due.is_none_or(|act| act().is_ok()), "what happens meanwhile happens");
    }
}

pub(super) struct Called<'a> {
    pub(super) agent: Option<&'a str>,
    pub(super) id: &'a str,
    pub(super) event: &'a str,
}

pub(super) struct Repository {
    pub(super) folder: TempDir,
    pub(super) clock: Acting,
}

impl Repository {
    pub(super) fn new() -> io::Result<Self> {
        let folder = tempdir()?;
        let clock = Acting { at: Cell::new(BEFORE_EVERY_FILE), act: RefCell::new(None) };
        let own = Self { folder, clock };
        filled(&own, "one")?;
        joined(&own, "lane", "lane")?;
        for file in ["config", "info/private", "hooks/sample", "sift-stamp"] {
            own.put(&format!(".git/{file}"), "as it was made\n")?;
        }
        own.put(&format!(".git/sift-guard/{PROGRAM}"), "the placed guard")?;
        Ok(own)
    }

    pub(super) fn path(&self, named: &str) -> PathBuf {
        let own = named.strip_prefix(".git").map(|rest| format!("one/.git{rest}"));
        self.folder.path().join(own.as_deref().unwrap_or(named))
    }

    pub(super) fn put(&self, file: &str, text: &str) -> io::Result<()> {
        put(self.folder.path(), &self.path(file).to_string_lossy(), text)
    }

    pub(super) fn place(&self, named: &str) -> String {
        let path = self.path(named);
        let (top, rest) = named.split_once('/').unwrap_or((named, ""));
        assert!(path.starts_with(self.folder.path()), "{named}");
        format!("{}/{rest}", key(&self.path(top)))
    }

    pub(super) fn asked(&self, called: &Called<'_>, tool: &str, input: &Value) -> Answer {
        stood(self, "one", called, &json!({"tool_name": tool, "tool_input": input}))
    }

    pub(super) fn ran(&self, agent: Option<&str>, id: &str, event: &str, command: &str) -> Answer {
        self.asked(&Called { agent, id, event }, "Bash", &json!({"command": command}))
    }

    pub(super) fn begun(&self, agent: &str, id: &str) -> Answer {
        self.ran(Some(agent), id, "PreToolUse", "sh docs/run.sh")
    }

    pub(super) fn ended(&self, agent: &str, id: &str) -> Answer {
        self.ran(Some(agent), id, "PostToolUse", "sh docs/run.sh")
    }

    pub(super) fn reviewed(&self, id: &str, act: impl FnOnce() -> io::Result<()>) -> io::Result<Answer> {
        assert_eq!(self.ran(None, id, "PreToolUse", "sh docs/run.sh"), Answer::Passed);
        act()?;
        Ok(self.ran(None, id, "PostToolUse", "sh docs/run.sh"))
    }

    pub(super) fn notes(&self) -> io::Result<usize> {
        Ok(fs::read_dir(self.path(".git/sift-guard/calls"))?.count())
    }
}

fn filled(own: &Repository, tree: &str) -> io::Result<()> {
    FILES
        .iter()
        .try_for_each(|file| own.put(&format!("{tree}/{file}"), &format!("the first text of {file} in {tree}\n")))
}

pub(super) fn joined(own: &Repository, name: &str, tree: &str) -> io::Result<()> {
    let registered = own.path(&format!(".git/worktrees/{name}"));
    fs::create_dir_all(&registered)?;
    put(&registered, "index", "")?;
    put(&registered, "gitdir", &format!("{}\n", own.path(tree).join(".git").display()))?;
    own.put(&format!("{tree}/.git"), &format!("gitdir: {}\n", registered.display()))?;
    filled(own, tree)
}

pub(super) fn stood(own: &Repository, stand: &str, called: &Called<'_>, asked: &Value) -> Answer {
    let root = own.path("one");
    let mut call = asked.clone();
    if let Some(fields) = call.as_object_mut() {
        fields.insert("hook_event_name".to_owned(), json!(called.event));
        fields.insert("cwd".to_owned(), json!(own.path(stand)));
        fields.extend(called.agent.map(|agent| ("agent_id".to_owned(), json!(agent))));
        fields.extend((!called.id.is_empty()).then(|| ("tool_use_id".to_owned(), json!(called.id))));
    }
    let station = Station { root: &root, temp: own.folder.path().join("temp"), clock: &own.clock };
    events::answer(&station, &call.to_string())
}

pub(super) fn silence(own: &Repository, call: &str) -> Answer {
    let root = own.path("one");
    events::silence(&Station { root: &root, temp: own.folder.path().join("temp"), clock: &own.clock }, call)
}

pub(super) fn tracked() -> io::Result<Repository> {
    let clock = Acting { at: Cell::new(BEFORE_EVERY_FILE), act: RefCell::new(None) };
    let own = Repository { folder: tempdir()?, clock };
    for file in FILES {
        own.put(&format!("one/{file}"), "as it was made\n")?;
        crate::aged(&own.path("one").join(file))?;
    }
    crate::snapshot(&own.path("one"))?;
    let lane = own.path("lane").to_string_lossy().into_owned();
    xtask::files::git(&own.path("one"), &["worktree", "add", "--quiet", "--detach", &lane])?;
    own.put(&format!(".git/sift-guard/{PROGRAM}"), "the placed guard")?;
    Ok(own)
}

pub(super) fn changed(place: &str) -> Answer {
    Answer::Refused(format!("{place} {CHANGED_FILES}"))
}

#[test]
fn a_change_of_a_gate_file_is_told_after_the_call_whatever_the_command_was() -> Tested {
    let commands = [
        "F=xtask/src/a.rs; echo x > $F",
        "sh docs/run.sh",
        "./target/tool --all",
        "python - <<'EOF'\nimport pathlib\n[p.write_text('') for p in pathlib.Path('.').rglob('*.rs')]\nEOF",
    ];
    let written = [
        "one/xtask/src/a.rs",
        "one/xtask/src/fresh/new.rs",
        "one/proof/seal",
        "one/hooks/pre-commit",
        "one/AGENTS.md",
        "one/Cargo.toml",
        "one/.claude/settings.local.json",
        "lane/xtask/src/a.rs",
        "lane/proof/ledger/core.txt",
        ".git/config",
        ".git/info/private",
        ".git/info/exclude",
        ".git/info/attributes",
        ".git/hooks/pre-push",
        ".git/sift-stamp",
        ".git/worktrees/lane/sift-stamp",
        &format!(".git/sift-guard/{PROGRAM}"),
        &format!(".git/sift-guard/{PROGRAM}.placed"),
        ".git/sift-guard/held/nobody",
        ".git/sift-guard/faults",
    ];
    for (file, command) in written.iter().zip(commands.iter().cycle()) {
        let own = Repository::new()?;
        assert_eq!(own.ran(Some("a"), "1", "PreToolUse", command), Answer::Passed, "{command}");
        own.put(file, "another text")?;
        assert_eq!(own.ran(Some("a"), "1", "PostToolUse", command), changed(&own.place(file)), "{file}");
        assert_eq!(own.notes()?, 0, "{file}");
    }
    for file in ["one/proof/ledger/core.txt", "lane/AGENTS.md", ".git/info/private"] {
        let own = Repository::new()?;
        assert_eq!(own.begun("a", "1"), Answer::Passed);
        fs::remove_file(own.path(file))?;
        assert_eq!(own.ended("a", "1"), changed(&own.place(file)), "{file}");
    }
    Ok(())
}

#[test]
fn a_call_that_changes_nothing_of_the_gate_passes_before_and_after() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    let free = ["one/crates/one/src/lib.rs", "one/docs/new.md", "lane/target/out.txt", ".git/index", ".git/info/refs"];
    for file in free {
        own.put(file, "free")?;
    }
    own.put("one/.claude/worktrees/agent-1/xtask/src/a.rs", "a tree of its own")?;
    crate::aged(&own.path("one/xtask/src/a.rs"))?;
    assert_eq!(own.ended("a", "1"), Answer::Passed);
    assert_eq!((own.notes()?, own.path(".git/sift-guard/faults").exists()), (0, false));
    Ok(())
}

#[test]
fn a_call_that_failed_is_looked_at_too_and_one_without_a_note_passes() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "cut short")?;
    assert_eq!(own.ran(Some("a"), "2", "PostToolUseFailure", "false"), Answer::Passed);
    assert_eq!(own.ran(Some("a"), "", "PostToolUse", "ls"), Answer::Passed);
    assert_eq!(own.ran(Some("a"), "1", "PostToolUseFailure", "false"), changed(&own.place("one/AGENTS.md")));
    Ok(())
}

#[test]
fn a_held_agent_only_reads_and_nobody_else_is_held() -> Tested {
    let own = Repository::new()?;
    let place = own.place("one/AGENTS.md");
    assert_eq!((own.begun("a", "1"), own.begun("a", "2")), (Answer::Passed, Answer::Passed));
    own.put("one/AGENTS.md", "changed")?;
    assert_eq!(own.ended("a", "1"), changed(&place));
    let holding = |named: &str| Answer::Refused(format!("{named} {HOLDING}"));
    assert_eq!(own.begun("a", "3"), holding(&place));
    let call = |event| Called { agent: Some("a"), id: "4", event };
    for (tool, input) in [("Write", json!({"file_path": "docs/new.md"})), ("SomeNewTool", json!({}))] {
        assert_eq!(own.asked(&call("PreToolUse"), tool, &input), holding(&place), "{tool}");
    }
    for event in ["PreToolUse", "PostToolUse"] {
        assert_eq!(own.asked(&call(event), "Read", &json!({"file_path": "AGENTS.md"})), Answer::Passed);
    }
    assert_eq!((own.begun("b", "5"), own.ended("b", "5")), (Answer::Passed, Answer::Passed));
    own.put("one/proof/seal", "changed")?;
    let both = format!("{place}, {}", own.place("one/proof/seal"));
    assert_eq!(own.ended("a", "2"), changed(&both));
    assert_eq!(own.begun("a", "6"), holding(&both));
    fs::remove_dir_all(own.path(".git/sift-guard/held"))?;
    assert_eq!(own.begun("a", "7"), Answer::Passed);
    Ok(())
}

#[test]
fn a_long_list_of_changed_files_is_cut_where_it_is_told() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    for number in 0..10 {
        own.put(&format!("one/hooks/n{number}"), "new")?;
    }
    let shown: Vec<String> = (0..8).map(|number| own.place(&format!("one/hooks/n{number}"))).collect();
    assert_eq!(own.ended("a", "1"), changed(&format!("{} and 2 more", shown.join(", "))));
    Ok(())
}

pub(super) fn told(event: &str, text: &str) -> Answer {
    Answer::Told(json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": text}}).to_string())
}

#[test]
fn the_reviewer_is_told_of_each_fault_once_after_whatever_call_ends_next() -> Tested {
    let own = Repository::new()?;
    for (agent, file) in [("a\n1", "one/AGENTS.md"), ("b", "lane/proof/seal")] {
        assert_eq!(own.begun(agent, agent), Answer::Passed);
        own.put(file, "changed")?;
        assert_eq!(own.ended(agent, agent), changed(&own.place(file)));
    }
    let fault = |agent: &str, file: &str| {
        let hold = own.place(&format!(".git/sift-guard/held/{}", xtask::seal::hashed_whole(agent.as_bytes())));
        assert!(std::path::Path::new(&hold).is_absolute() && fs::metadata(&hold).is_ok(), "{hold}");
        let shown: String = agent.chars().filter(|letter| *letter != '\n').collect();
        format!("{shown} changed {}; to let it go on, delete \"{hold}\"", own.place(file))
    };
    let news = format!("{NEWS}: {}; {}", fault("a\n1", "one/AGENTS.md"), fault("b", "lane/proof/seal"));
    let read = |event| own.asked(&Called { agent: None, id: "9", event }, "Read", &json!({}));
    assert_eq!(read("PreToolUse"), Answer::Passed);
    assert_eq!(read("PostToolUse"), told("PostToolUse", &news));
    assert_eq!(read("PostToolUse"), Answer::Passed);
    assert_eq!(own.reviewed("10", || Ok(()))?, Answer::Passed);
    Ok(())
}

#[test]
fn many_faults_are_told_in_parts_and_the_record_keeps_the_newest() -> Tested {
    let own = Repository::new()?;
    let lines = |lead: &str, numbers: std::ops::Range<usize>| {
        numbers.map(|number| format!("{lead} fault {number}\n")).collect::<Vec<_>>().concat()
    };
    own.put(".git/sift-guard/faults", &lines("new", 0..10))?;
    let read = || own.asked(&Called { agent: None, id: "", event: "PostToolUseFailure" }, "Read", &json!({}));
    let named = |numbers: std::ops::Range<usize>| {
        let faults: Vec<String> = numbers.map(|number| format!("fault {number}")).collect();
        told("PostToolUseFailure", &format!("{NEWS}: {}", faults.join("; ")))
    };
    assert_eq!((read(), read(), read()), (named(0..8), named(8..10), Answer::Passed));
    let most = xtask::blames::MOST_FAULTS;
    own.put(".git/sift-guard/faults", &lines("told", 0..most))?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    own.put("one/AGENTS.md", "changed")?;
    assert_eq!(own.ended("a", "1"), changed(&own.place("one/AGENTS.md")));
    let kept = fs::read_to_string(own.path(".git/sift-guard/faults"))?;
    assert_eq!((kept.lines().count(), kept.lines().next()), (most, Some("told fault 1")));
    Ok(())
}

#[test]
fn what_cannot_be_looked_at_is_refused_before_a_call_and_told_after_it() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    let file = own.path("one").join("xtask/src/a.rs");
    own.put("one/xtask/src/a.rs", "a longer text than the one before, so that it is read again")?;
    let shut = crate::unreadable(&file)?;
    let why = format!("{}: {}", file.display(), crate::failure(fs::read(&file)));
    assert_eq!(own.begun("a", "2"), Answer::Refused(format!("{UNLOOKED}: {why}")));
    assert_eq!(own.ended("a", "1"), Answer::Refused(format!("{UNLOOKED_AFTER}: {why}")));
    let before = own.ran(None, "3", "PreToolUse", "ls");
    assert_eq!(before, told("PreToolUse", &format!("{UNNOTED}: {why}")));
    drop(shut);
    Ok(())
}

#[test]
fn a_folder_without_a_repository_and_a_note_cut_short_are_told_as_unreadable() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    for note in fs::read_dir(own.path(".git/sift-guard/calls"))? {
        fs::write(note?.path(), "cut short")?;
    }
    let cut = format!("{UNLOOKED_AFTER}: {}", xtask::notes::UNREADABLE_NOTE);
    assert_eq!(own.ended("a", "1"), Answer::Refused(cut));
    assert_eq!(own.notes()?, 0);
    fs::remove_dir_all(own.path(".git"))?;
    let why = crate::failure(fs::read(own.path(".git")));
    assert_eq!(own.begun("a", "2"), Answer::Refused(format!("{UNLOOKED}: {why}")));
    Ok(())
}

#[test]
fn an_old_note_goes_with_the_next_call_and_a_young_one_stays() -> Tested {
    let own = Repository::new()?;
    assert_eq!(own.begun("a", "1"), Answer::Passed);
    let young: Vec<PathBuf> = fs::read_dir(own.path(".git/sift-guard/calls"))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<_, _>>()?;
    own.put(".git/sift-guard/calls/agent-old", "")?;
    crate::aged(&own.path(".git/sift-guard/calls/agent-old"))?;
    assert_eq!(own.begun("a", "2"), Answer::Passed);
    assert!(!own.path(".git/sift-guard/calls/agent-old").exists());
    assert_eq!((young.len(), young.iter().all(|note| note.exists()), own.notes()?), (1, true, 2));
    Ok(())
}

#[test]
fn what_can_be_told_before_a_call_is_refused_before_it_and_leaves_no_note() -> Tested {
    let own = Repository::new()?;
    let call = Called { agent: Some("a"), id: "1", event: "PreToolUse" };
    let refused = |text: String| Answer::Refused(text);
    let gate = json!({"file_path": "proof/seal"});
    assert_eq!(own.asked(&call, "Write", &gate), refused(format!("proof/seal: proof: {GATE_FILE}")));
    assert_eq!(own.asked(&call, "SomeNewTool", &json!({})), refused(format!("SomeNewTool: {UNKNOWN_TOOL}")));
    assert_eq!(own.asked(&call, "Bash", &json!({"command": 5})), refused(UNREAD.to_owned()));
    assert_eq!(own.begun("a", ""), refused(UNREAD.to_owned()));
    assert_eq!(own.asked(&call, "Read", &gate), Answer::Passed);
    assert!(!own.path(".git/sift-guard/calls").exists());
    let silent =
        |agent: Value| silence(&own, &json!({"tool_name": "Bash", "tool_input": {}, "agent_id": agent}).to_string());
    assert_eq!(silent(json!("a")), refused(format!("{UNLOOKED}: it took too long")));
    assert_eq!(silent(Value::Null), told("PreToolUse", &format!("{UNNOTED}: it took too long")));
    assert_eq!(silence(&own, "no call"), refused(UNREAD.to_owned()));
    Ok(())
}

#[test]
fn a_link_among_the_gates_files_is_told_by_where_it_leads() -> Tested {
    let own = Repository::new()?;
    fs::create_dir_all(own.path("one/docs"))?;
    fs::create_dir_all(own.path("one/crates"))?;
    crate::links::link(&own.path("one/hooks/way"), &own.path("one/docs"))?;
    assert_eq!((own.begun("a", "1"), own.ended("a", "1")), (Answer::Passed, Answer::Passed));
    assert_eq!(own.begun("a", "2"), Answer::Passed);
    let way = own.path("one/hooks/way");
    fs::remove_dir(&way).or_else(|_link| fs::remove_file(&way))?;
    crate::links::link(&way, &own.path("one/crates"))?;
    assert_eq!(own.ended("a", "2"), changed(&own.place("one/hooks/way")));
    Ok(())
}

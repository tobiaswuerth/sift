use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use xtask::grounds::Grounds;
use xtask::guard;

use crate::Tested;

const SCRATCH: &str = "C:/Users/made up/Temp/claude/s/0042/scratchpad";

fn grounds() -> Grounds {
    Grounds {
        trees: vec![PathBuf::from("D:/work/one"), PathBuf::from("D:/lanes/three")],
        temp: PathBuf::from("C:\\Users\\Made Up\\Temp"),
    }
}

fn called(tool: &str, stand: Option<&str>, input: &Value) -> Option<String> {
    let mut call = json!({"tool_name": tool, "tool_input": input, "agent_id": "agent-1"});
    if let (Some(stand), Some(fields)) = (stand, call.as_object_mut()) {
        let _before = fields.insert("cwd".to_owned(), json!(stand));
    }
    guard::refusal(&grounds(), &call.to_string())
}

fn wrote(stand: Option<&str>, path: &str) -> Option<String> {
    called("Write", stand, &json!({"file_path": path, "content": "x"}))
}

fn assert_refused(refused: Option<String>, path: &str) {
    assert_eq!(refused.unwrap_or_default(), grounds().told(path), "{path}");
}

#[test]
fn a_file_tool_writes_in_the_repository_its_worktrees_and_a_scratch_folder_alone() {
    let scratch = |rest: &str| format!("{SCRATCH}{rest}");
    for path in [
        "D:/work/one/crates/one/notes.md",
        "d:\\WORK\\one\\docs\\new.md",
        "/cygdrive/d/work/one/docs/new.md",
        "/mnt/d/work/one/docs/new.md",
        "/d/work/one/docs/new.md",
        "\\\\?\\D:\\work\\one\\docs\\new.md",
        "D:/work/one/.claude/worktrees/agent-1/crates/one/src/lib.rs",
        "D:/lanes/three/crates/one/src/lib.rs",
        "docs/new.md",
        &scratch("/notes.md"),
        &scratch("\\deep\\notes.md"),
        "C:/Users/Made Up/Temp/claude/a-project/a-session/scratchpad/notes.md",
        "c:/users/MADE UP/temp/claude/s/0042/other/../scratchpad/notes.md",
    ] {
        assert_eq!(wrote(Some("D:/work/one"), path), None, "{path}");
    }
    for path in [
        "C:/Users/made up/notes.md",
        "~/notes.md",
        "D:/notes.md",
        "D:/work/two/notes.md",
        "D:/work/one-two/notes.md",
        "D:/work/one/../two/notes.md",
        "D:/work/notes.md",
        "\\\\another\\share\\notes.md",
        "/tmp/notes.md",
        "C:/Users/made up/Temp/notes.md",
        "C:/Users/made up/Temp/claude/s/0042/notes.md",
        "C:/Users/made up/Temp/claude/s/0042/scratchpad/../notes.md",
        "C:/Users/made up/Temp/other/s/0042/scratchpad/notes.md",
        "C:/Users/made up/Temp/claude/s/scratchpad/notes.md",
        "C:/Users/made up/Temp/claude/s/0042/other/scratchpad/notes.md",
        "../two/notes.md",
    ] {
        assert_refused(wrote(Some("D:/work/one"), path), path);
    }
    assert_refused(wrote(Some("D:/work/two"), "notes.md"), "notes.md");
    assert_eq!(wrote(None, "notes.md"), None);
    assert_eq!(called("Read", None, &json!({"file_path": "D:/notes.md"})), None);
}

#[test]
fn the_gates_files_are_held_in_every_tree_of_the_repository() {
    let file = "D:/lanes/three/xtask/src/lib.rs";
    assert_eq!(wrote(Some("D:/work/one"), file), Some(format!("{file}: xtask: {}", guard::GATE_FILE)));
}

#[test]
fn the_refusal_names_the_path_and_the_two_places() {
    let said = grounds().told("D:/notes.md").replace('\\', "/");
    assert_eq!(
        said,
        "D:/notes.md: a sub-agent writes and deletes in two places only, the repository with its worktrees \
         (D:/work/one) and the scratch folder of its session (under C:/Users/Made Up/Temp/claude): use a full path in \
         one of them"
    );
}

#[test]
fn the_grounds_are_every_tree_of_the_repository_whichever_of_them_built_the_guard() -> Tested {
    let folder = tempfile::tempdir()?;
    let (main, lane) = (folder.path().join("main"), folder.path().join("lane"));
    let registered = main.join(".git/worktrees/lane");
    fs::create_dir_all(&registered)?;
    fs::create_dir_all(&lane)?;
    fs::write(lane.join(".git"), format!("gitdir: {}\n", registered.display()))?;
    fs::write(registered.join("gitdir"), format!("{}\n", lane.join(".git").display()))?;
    let temp = PathBuf::from("temp");
    let wanted = Grounds { trees: vec![main.clone(), lane.clone()], temp: temp.clone() };
    assert_eq!(Grounds::read(&main, temp.clone()), wanted);
    assert_eq!(Grounds::read(&lane, temp.clone()), wanted);
    fs::remove_dir_all(main.join(".git/worktrees"))?;
    assert_eq!(Grounds::read(&main, temp.clone()).trees, [main]);
    let bare = Path::new("no such folder");
    assert_eq!(Grounds::read(bare, temp).trees, [bare]);
    Ok(())
}

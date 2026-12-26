use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::json;
use xtask::grounds::{Grounds, homestead};
use xtask::guard;

use crate::Tested;
use crate::guard::gate;

#[cfg(windows)]
fn link(from: &Path, to: &Path) -> io::Result<()> {
    let native = |path: &Path| path.components().collect::<PathBuf>();
    let mut maker = std::process::Command::new("cmd");
    let status = maker.args(["/c", "mklink", "/J"]).arg(native(from)).arg(native(to)).output()?.status;
    if status.success() { Ok(()) } else { Err(io::Error::other("no junction was made")) }
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(to, from)
}

struct Linked {
    folder: tempfile::TempDir,
    grounds: Grounds,
}

impl Linked {
    fn new() -> io::Result<Self> {
        let folder = tempfile::tempdir()?;
        let root = folder.path().join("one");
        for name in ["one/proof", "one/docs", "one/crates", "elsewhere", "gone"] {
            fs::create_dir_all(folder.path().join(name))?;
        }
        link(&root.join("docs/whole"), &root)?;
        link(&root.join("docs/held"), &root.join("proof"))?;
        link(&root.join("docs/free"), &root.join("crates"))?;
        link(&root.join("docs/away"), &folder.path().join("elsewhere"))?;
        link(&root.join("docs/dangling"), &folder.path().join("gone"))?;
        fs::remove_dir(folder.path().join("gone"))?;
        Ok(Self { grounds: Grounds { trees: vec![root], temp: folder.path().join("temp") }, folder })
    }

    fn wrote(&self, path: &str) -> Option<String> {
        self.asked("Write", &json!({"file_path": self.folder.path().join("one").join(path)}))
    }

    fn asked(&self, tool: &str, input: &serde_json::Value) -> Option<String> {
        let stand = self.folder.path().join("one");
        let call = json!({"tool_name": tool, "tool_input": input, "agent_id": "agent-1", "cwd": stand});
        guard::refusal(&self.grounds, &call.to_string())
    }

    fn told(&self, path: &str) -> String {
        self.grounds.told(&self.folder.path().join("one").join(path).to_string_lossy())
    }
}

#[test]
fn a_link_is_followed_to_the_place_it_leads_to() -> Tested {
    let linked = Linked::new()?;
    for (path, top) in
        [("docs/whole/proof/seal", "proof"), ("docs/held/seal", "proof"), ("docs/whole/hooks/new", "hooks")]
    {
        let refused = linked.wrote(path).unwrap_or_default();
        assert!(refused.ends_with(&format!(": {}", gate(top))), "{path}: {refused}");
    }
    for path in ["docs/free/one/src/lib.rs", "docs/new.md", "docs/whole/docs/new.md"] {
        assert_eq!(linked.wrote(path), None, "{path}");
    }
    for path in ["docs/away/new.md", "docs/dangling/new.md", "docs/dangling"] {
        assert_eq!(linked.wrote(path), Some(linked.told(path)), "{path}");
    }
    for (command, top) in [("rm docs/held/seal", "proof"), ("echo x > docs/whole/AGENTS.md", "AGENTS.md")] {
        assert_eq!(linked.asked("Bash", &json!({"command": command})), Some(gate(top)), "{command}");
    }
    Ok(())
}

#[test]
fn a_link_to_the_gate_or_out_of_the_repository_is_not_made() -> Tested {
    let linked = Linked::new()?;
    for (tool, command, top) in [
        ("Bash", "ln -s .. docs/x", "xtask"),
        ("Bash", "cd docs && ln -s ../proof x", "proof"),
        ("Bash", "ln AGENTS.md docs/x", "AGENTS.md"),
        ("PowerShell", "New-Item -ItemType Junction -Path docs/x -Target .", "xtask"),
        ("PowerShell", "New-Item -ItemType SymbolicLink -Path docs/x -Value proof", "proof"),
        ("PowerShell", "cmd /c mklink /J docs\\x .", "xtask"),
    ] {
        assert_eq!(linked.asked(tool, &json!({"command": command})), Some(gate(top)), "{command}");
    }
    let away = json!({"command": "ln -s /tmp/out docs/x"});
    assert_eq!(linked.asked("Bash", &away), Some(linked.grounds.told("/tmp/out")));
    assert_eq!(
        linked.asked("Bash", &json!({"command": "ln -s ../crates docs/x"})),
        Some(linked.grounds.told("../crates"))
    );
    assert_eq!(linked.asked("Bash", &json!({"command": "ln -s crates docs/x"})), None);
    Ok(())
}

#[test]
fn a_guard_kept_in_the_git_folder_serves_that_repository_though_its_own_tree_is_gone() -> Tested {
    let folder = tempfile::tempdir()?;
    let main = folder.path().join("main");
    let program = main.join(".git/sift-guard/xtask");
    fs::create_dir_all(main.join(".git/sift-guard"))?;
    let gone = folder.path().join("lane");
    assert_eq!(homestead(&gone, &program), gone);
    fs::write(main.join(".git/HEAD"), "ref: refs/heads/v4\n")?;
    assert_eq!(homestead(&gone, &program), main);
    assert_eq!(homestead(&main, Path::new("xtask")), main);
    Ok(())
}

#[test]
fn a_tree_whose_record_cannot_be_read_takes_no_other_with_it() -> Tested {
    let folder = tempfile::tempdir()?;
    let (main, lane) = (folder.path().join("main"), folder.path().join("lane"));
    fs::create_dir_all(main.join(".git/worktrees/broken"))?;
    fs::create_dir_all(main.join(".git/worktrees/lane"))?;
    fs::write(main.join(".git/worktrees/lane/gitdir"), format!("{}\n", lane.join(".git").display()))?;
    assert_eq!(Grounds::read(&main, PathBuf::from("temp")).trees, [main, lane]);
    Ok(())
}

#[test]
fn a_place_of_which_nothing_exists_is_judged_as_it_is_written() {
    let grounds = Grounds { trees: vec![PathBuf::from("made-up/one")], temp: PathBuf::from("made-up/temp") };
    let wrote = |path: &str| {
        let call =
            json!({"tool_name": "Write", "tool_input": {"file_path": path}, "agent_id": "a", "cwd": "/made-up/one"});
        guard::refusal(&grounds, &call.to_string())
    };
    assert_eq!(wrote("docs/new.md"), None);
    assert_eq!(wrote("proof/seal"), Some(format!("proof/seal: {}", gate("proof"))));
    assert_eq!(wrote("../two"), Some(grounds.told("../two")));
}

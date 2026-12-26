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

fn ran(stand: &str, command: &str) -> Option<String> {
    called("Bash", Some(stand), &json!({"command": command}))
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
    let held = format!("xtask: {}", guard::GATE_FILE);
    let file = "D:/lanes/three/xtask/src/lib.rs";
    assert_eq!(wrote(Some("D:/work/one"), file), Some(format!("{file}: {held}")));
    assert_eq!(ran("D:/work/one", &format!("echo x > {file}")), Some(held));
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
fn a_shell_command_that_writes_or_deletes_outside_is_refused_in_every_plain_form() {
    for (command, path) in [
        ("echo x > D:/out.txt", "D:/out.txt"),
        ("echo x>D:/out.txt", "D:/out.txt"),
        ("{ rm D:/out.txt; }", "D:/out.txt"),
        ("if ($found) { del D:\\out.txt }", "D:\\out.txt"),
        ("echo x >> D:/out.txt", "D:/out.txt"),
        ("echo x >| D:/out.txt", "D:/out.txt"),
        ("cargo test 2>D:/out.txt", "D:/out.txt"),
        ("cargo test &> D:/out.txt", "D:/out.txt"),
        ("Get-ChildItem *> D:\\out.txt", "D:\\out.txt"),
        ("cp notes.md D:/out/", "D:/out/"),
        ("cp -t D:/out notes.md", "D:/out"),
        ("cp --target-directory=D:/out notes.md", "D:/out"),
        ("copy /y notes.md D:\\out", "D:\\out"),
        ("mv D:/out/notes.md .", "D:/out/notes.md"),
        ("mv notes.md D:/out", "D:/out"),
        ("rm -rf D:/out", "D:/out"),
        ("rm -r notes.md \"D:/my out\"", "D:/my out"),
        ("/bin/rm -rf '/tmp/out'", "/tmp/out"),
        ("rm.exe ../two/notes.md", "../two/notes.md"),
        ("rm -rf ~/out", "~/out"),
        ("rm -rf $HOME/out", "$HOME/out"),
        ("rmdir D:/out", "D:/out"),
        ("rd /s /q D:\\out", "D:\\out"),
        ("mkdir -p docs/new D:/out", "D:/out"),
        ("mkdir -m 755 D:/out", "D:/out"),
        ("touch D:/out", "D:/out"),
        ("cat notes.md | tee -a D:/out.txt", "D:/out.txt"),
        ("del /q D:\\out.txt", "D:\\out.txt"),
        ("Remove-Item -Recurse -Force D:\\out", "D:\\out"),
        ("Remove-Item -LiteralPath docs/new, D:\\out", "D:\\out"),
        ("Copy-Item -Destination D:\\out -Path notes.md", "D:\\out"),
        ("Copy-Item notes.md D:\\out", "D:\\out"),
        ("Move-Item -Path notes.md -Destination D:\\out", "D:\\out"),
        ("New-Item -ItemType Directory -Path D:\\out", "D:\\out"),
        ("Set-Content -Value 'some text' -Path D:\\out.txt", "D:\\out.txt"),
        ("'text' | Out-File -Encoding utf8 -FilePath D:\\out.txt", "D:\\out.txt"),
        ("Remove-Item $env:USERPROFILE\\out", "$env:USERPROFILE\\out"),
        ("cd /tmp && rm -rf out", "out"),
        ("cd ..; cd two; echo x > out", "out"),
        ("if [ -d docs ]; then rm -rf D:/out; fi", "D:/out"),
        ("for one in 1 2; do rm D:/out; done", "D:/out"),
        ("(cd docs && rm D:/out)", "D:/out"),
        ("S=docs; TOOL=x sudo rm D:/out", "D:/out"),
        ("bash -c \"rm -rf D:/out\"", "D:/out"),
        ("powershell -NoProfile -Command \"Remove-Item 'D:/my out'\"", "D:/my out"),
    ] {
        assert_refused(ran("D:/work/one", command), path);
    }
}

#[test]
fn a_command_of_several_lines_is_read_without_its_remarks_and_the_text_it_hands_on() {
    for (command, path) in [
        ("cat <<EOF\nrm D:/out.txt", "D:/out.txt"),
        ("echo 'me@'\nrm D:/out.txt", "D:/out.txt"),
        ("@'\nx\n'@ | Set-Content D:/out.txt", "D:/out.txt"),
        ("# it isn't there\nrm D:/out.txt", "D:/out.txt"),
        ("cat > docs/new.md <<'EOF'\nrm D:/kept\nEOF\nrm D:/out", "D:/out"),
        ("cp notes.md \\\n  D:/out", "D:/out"),
    ] {
        assert_refused(ran("D:/work/one", command), path);
    }
    let ticked = json!({"command": "Copy-Item notes.md `\n  D:/out"});
    assert_refused(called("PowerShell", Some("D:/work/one"), &ticked), "D:/out");
    assert_eq!(called("Bash", Some("D:/work/one"), &ticked), Some(xtask::guard::UNREAD.to_owned()));
}

#[test]
fn a_shell_command_that_stays_inside_reads_or_hides_its_target_passes() {
    for command in [
        "cargo test > target/out.txt 2>&1",
        "cargo test > /dev/null 2>/dev/null",
        "Get-ChildItem 2>$null",
        "cat D:/notes.md; ls /tmp; Get-Content C:/Users/other/notes.md",
        "grep 'a > D:/out' docs/new.md",
        "wc -l < D:/notes.md",
        "sort <D:/notes.md >docs/new.md",
        "cp D:/notes.md docs/",
        "cp D:/notes.md .",
        "Copy-Item D:/notes.md",
        "Copy-Item -Path D:/notes.md -Destination docs",
        "rm -rf target/out",
        "rm -rf \"C:/Users/made up/Temp/claude/s/0042/scratchpad/out\"",
        "mkdir -p /cygdrive/d/work/one/target/out",
        "rm -rf $S/out",
        "New-Item -ItemType File -Name D:/x -Path docs",
        "Set-Content docs/new.md -Value 'D:/out'",
        "'text' | Set-Content docs/new.md",
        "cd D:/work/two && cat notes.md && cd D:/work/one && rm docs/new.md",
        "cd $S && rm -rf out",
        "popd; rm out",
        "cat > docs/new.md <<EOF\nrm D:/out\nEOF",
        "@'\nrm D:/out\n'@ | Set-Content docs/new.md",
        "# rm D:/out\nls",
        "echo 1 << 2",
        "bash docs/run.sh D:/out",
        "bash -c 'rm docs/new.md'",
        "echo x > docs/${name}.md",
        "",
    ] {
        assert_eq!(ran("D:/work/one", command), None, "{command}");
    }
    assert_refused(ran("D:/work/two", "rm notes.md"), "notes.md");
    assert_eq!(called("Bash", None, &json!({"command": "cd docs && rm notes.md"})), None);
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

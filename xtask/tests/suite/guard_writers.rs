use std::path::Path;

use serde_json::json;
use tempfile::tempdir;
use xtask::grounds::Grounds;
use xtask::guard;

use crate::guard::{assert_answers, free, gate, held, kept, shell, unread};

#[test]
fn git_in_its_reading_forms_passes_and_in_its_writing_ones_does_not() {
    let rows = [
        ("git tag -n5", free()),
        ("git tag -n5 v1", free()),
        ("git tag -l 'v*'", free()),
        ("git tag --sort -creatordate", free()),
        ("git branch --sort -committerdate", free()),
        ("git branch -a --sort=-committerdate", free()),
        ("git branch --format '%(refname)'", free()),
        ("git ls-remote origin", free()),
        ("git ls-remote --exit-code origin main", free()),
        ("git tag v1", kept("git tag")),
        ("git branch -D x", kept("git branch")),
        ("git branch --sort -committerdate new", kept("git branch")),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_packer_a_patch_and_a_search_are_judged_by_where_they_write() {
    let rows = [
        ("gzip -c proof/seal > docs/x", free()),
        ("gunzip -c a.gz > target/a", free()),
        ("patch -d target/x -p1 < a.diff", free()),
        ("find -L docs -name x -delete", free()),
        ("unzip a.zip -d docs/x", free()),
        ("unzip -l a.zip", free()),
        ("unzip -o a.zip -d docs", free()),
        ("unzip -p a.zip > docs/x", free()),
        ("gzip proof/seal", held("proof")),
        ("gzip -c docs/a > proof/x", held("proof")),
        ("patch -d proof -p1 < a.diff", held("proof")),
        ("find -L proof -name x -delete", held("proof")),
        ("unzip a.zip -dproof", held("proof")),
        ("unzip a.zip -d proof", held("proof")),
        ("unzip a.zip", held("xtask")),
        ("cp -r docs/{a,x/proof} .", held("proof")),
        ("cp -r docs/pro{o..o}f .", unread()),
        ("cd pro{o..o}f; rm seal", unread()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn a_mode_that_takes_a_right_away_is_no_option_of_chmod() {
    let rows = [
        ("chmod -x hooks/pre-commit", held("hooks")),
        ("chmod -w proof/seal", held("proof")),
        ("chmod -R -x hooks", held("hooks")),
        ("chmod u-x,g-x hooks/pre-commit", held("hooks")),
        ("chmod -x docs/run.sh", free()),
        ("chmod -R -x docs", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn what_sed_writes_runs_or_only_reads_is_told_from_its_script() {
    let rows = [
        ("sed -n '5w proof/x' docs/a.md", held("proof")),
        ("sed -n 's/a/b/pw proof/x' docs/a.md", held("proof")),
        ("sed -n 'wproof/x' docs/a.md", held("proof")),
        ("sed -i 's/a/b/w proof/x' docs/a.md", held("proof")),
        ("sed -e 's/a/b/' -e 'w proof/x' docs/a.md", held("proof")),
        ("sed --expression='5w proof/x' docs/a.md", held("proof")),
        ("sed -n '$w proof/x' docs/a.md", held("proof")),
        ("sed '/start/,/end/w proof/x' docs/a.md", held("proof")),
        ("sed 's|a|b|w proof/x' docs/a.md", held("proof")),
        ("sed -n '5{p;w proof/x\n}' docs/a.md", held("proof")),
        ("sed '1e rm proof/seal' docs/a.md", unread()),
        ("sed '1e ls' docs/a.md", unread()),
        ("sed 's/ w / /' docs/a.md", free()),
        ("sed 's/a/b' docs/a.md", free()),
        ("sed ':a;N;$!ba;s/x/y/' docs/a.md", free()),
        ("sed -n ':a;N;$!ba;w proof/x' docs/a.md", held("proof")),
        ("sed 's/x/ls/e' docs/a.md", unread()),
        ("sed -n '5w docs/x' docs/a.md", free()),
        ("sed 'y/abc/xyz/' docs/a.md", free()),
        ("sed -n '/a/,/b/p' docs/a.md", free()),
        ("sed 's/w/x/' docs/a.md", free()),
        ("sed '1r proof/x' docs/a.md", free()),
    ];
    assert_answers(shell, &rows);
}

#[test]
fn cargo_runs_no_alias_given_on_its_line_and_no_verb_of_vet_that_writes() {
    let rows = [
        ("cargo --config 'alias.s=\"run -p xtask --\"' s seal", kept("cargo --config with an alias")),
        ("cargo --config=alias.s=\"x\" s", kept("cargo --config with an alias")),
        ("cargo vet certify serde 1.0.0", kept("cargo vet certify")),
        ("cargo vet prune", kept("cargo vet prune")),
        ("cargo --config net.retry=3 check", free()),
        ("cargo vet", free()),
        ("cargo vet check", free()),
        ("cargo vet suggest", free()),
        ("cargo vet --locked", free()),
        ("timeout 60 ./sift-model pack models/patch", free()),
    ];
    assert_answers(shell, &rows);
}

fn stood(root: &Path, tool: &str, command: &str) -> Option<String> {
    let grounds = Grounds { trees: vec![root.to_path_buf()], temp: root.join("scratch") };
    let call = json!({"tool_name": tool, "tool_input": {"command": command}, "agent_id": "agent-1", "cwd": root});
    guard::refusal(&grounds, &call.to_string())
}

#[test]
fn after_a_move_to_a_folder_that_is_not_there_a_place_is_judged_from_both_folders() -> crate::Tested {
    let folder = tempdir()?;
    let root = folder.path();
    std::fs::create_dir_all(root.join("target/build"))?;
    for (command, answer) in [
        ("cd target/bulid; rm -rf *", Some(gate("xtask"))),
        ("cd nosuch; rm proof/seal", Some(gate("proof"))),
        ("cd nosuch; rm -rf proof", Some(gate("proof"))),
        ("cd target/build; rm -rf *", None),
        ("cd target/build; rm notes.txt", None),
        ("cd nosuch && rm -rf *", None),
        ("cd nosuch && rm proof/seal", None),
        ("cd nosuch; rm notes.txt", None),
    ] {
        assert_eq!(stood(root, "Bash", command), answer, "{command}");
    }
    assert_eq!(stood(root, "PowerShell", "cd nosuch; Remove-Item proof/seal"), Some(gate("proof")));
    assert_eq!(stood(root, "PowerShell", "cd target/build; Remove-Item *"), None);
    Ok(())
}

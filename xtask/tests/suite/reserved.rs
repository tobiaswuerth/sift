use xtask::reserved::{GitWords, git_set};
use xtask::signs::Tongue;

use crate::guard::reserved;
use crate::walks::ran_by;

fn assert_reserved(rows: &[(&str, &str)]) {
    for (command, what) in rows {
        assert_eq!(ran_by("Bash", command), Some(reserved(what)), "{command}");
    }
}

fn assert_free(commands: &[&str]) {
    for command in commands {
        assert_eq!(ran_by("Bash", command), None, "{command}");
    }
}

#[test]
fn the_reviewers_commands_are_refused_however_the_gate_tool_is_started() {
    assert_reserved(&[
        ("cargo run --manifest-path xtask/Cargo.toml -- seal", "xtask seal"),
        ("cargo run --manifest-path=xtask/Cargo.toml -- attest crates/one opus", "xtask attest"),
        ("cd xtask && cargo run -- sign", "xtask sign"),
        ("cargo r -q -p xtask api", "xtask api"),
        ("cargo +stable --color never xtask adopt crates/one", "xtask adopt"),
        ("cargo xtask -- seal", "xtask seal"),
        ("cd target/debug; cmd /c \"xtask.exe seal\"", "xtask seal"),
        ("cd target/debug; ./xtask seal", "xtask seal"),
        ("timeout 60 cargo xtask prove crates/one", "xtask prove"),
        ("chronic cargo xtask seal", "xtask seal"),
        ("powershell -c \"Start-Process cargo -ArgumentList 'xtask seal'\"", "xtask seal"),
        ("python -c \"import subprocess; subprocess.run(['cargo', 'xtask', 'seal'])\"", "xtask seal"),
    ]);
    assert_free(&[
        "cargo nextest run -p xtask api",
        "cargo test -p xtask -- seal",
        "cargo run -p sift-cli -- search api",
        "cargo xtask gate structure sealed",
        "ls xtask seal",
    ]);
}

#[test]
fn git_is_refused_in_every_place_that_runs_it() {
    assert_reserved(&[
        ("echo $(git commit -m x)", "git commit"),
        ("echo \"`git push`\"", "git push"),
        ("find . -name x -exec git add {} +", "git add"),
        ("ls | xargs git add", "git add"),
        ("chronic git commit", "git commit"),
        ("if ! git push; then ls; fi", "git push"),
        ("bash <<EOF\ngit push\nEOF", "git push"),
        ("python -c \"import os; os.system('git push')\"", "git push"),
        ("git $command", "git $command"),
        ("git --git-dir=.git log", "git --git-dir"),
        ("git --config-env=a.b=C log", "git --config-env"),
        ("export GIT_PAGER=./p.sh; git log", "git environment"),
        ("GIT_PAGER=./p.sh; git log", "git environment"),
    ]);
    assert_free(&["GIT_PAGER=cat git log", "python -c \"print('git push')\"", "GIT_DIR=x ls", "git -C ../two"]);
}

#[test]
fn a_variable_counts_for_git_only_where_git_knows_its_name() {
    let set = "git environment";
    assert_reserved(&[
        ("GIT_DIR=x git status", set),
        ("GIT_DIR=x; git status", set),
        ("GIT_DIR+=x; git status", set),
        ("export GIT_WORK_TREE=..; git status", set),
        ("export GIT_INDEX_FILE; git status", set),
        ("GIT_SSH_COMMAND=./p.sh git ls-remote", set),
        ("GIT_TRACE2_EVENT=proof/x git status", set),
        ("GIT_REDIRECT_STDOUT=proof/x git status", set),
        ("GIT_CONFIG_KEY_0=core.pager git log", set),
        ("GIT_EXEC_PATH=. git log", set),
        ("GIT_ASKPASS=./p.sh git ls-remote", set),
        ("cmd /c \"set git_dir=x&& git status\"", set),
    ]);
    assert_free(&[
        "GIT_ROOT=$(git rev-parse --show-toplevel); git -C \"$GIT_ROOT\" log",
        "git_dir=$(git rev-parse --git-dir) && git status",
        "GIT_SHA=$(git rev-parse HEAD); git log \"$GIT_SHA\"",
        "GIT_DIRTY=$(git status --short); git log -1",
        "export GIT_BRANCH=v4; git log \"$GIT_BRANCH\"",
        "GIT_OPTIONAL_LOCKS=0 git status",
        "GIT_TERMINAL_PROMPT=0 git ls-remote",
    ]);
}

#[test]
fn git_reads_in_every_form_that_changes_nothing() {
    assert_free(&[
        "git -C /elsewhere log --oneline -3",
        "git -C ../two -C deeper status",
        "git worktree list --porcelain",
        "git check-attr -a -- docs/new.md",
        "git merge-base HEAD v4",
        "git rev-list --count HEAD",
        "git for-each-ref refs/heads",
        "git stash list",
        "git stash show -p",
        "git remote -v",
        "git remote",
        "git remote get-url origin",
        "git reflog -5",
        "git submodule status",
        "git notes list",
        "git config core.hooksPath",
        "git config --global --get user.name",
        "git config --list --show-origin",
        "git branch --contains HEAD",
        "git branch --list 'm1*'",
        "git branch -a --sort=refname",
        "git tag",
        "git tag --list 'v*'",
        "git grep -e One -- docs",
        "git diff -- --output",
    ]);
    assert_reserved(&[
        ("git worktree add ../two", "git worktree"),
        ("git worktree remove ../two", "git worktree"),
        ("git stash", "git stash"),
        ("git stash pop", "git stash"),
        ("git remote -v update", "git remote"),
        ("git remote add other x", "git remote"),
        ("git reflog expire --all", "git reflog"),
        ("git config --global core.pager x", "git config"),
        ("git config --unset", "git config"),
        ("git branch -v other", "git branch"),
        ("git branch other", "git branch"),
        ("git tag v1", "git tag"),
        ("git submodule foreach ls", "git submodule"),
        ("git notes add -m x", "git notes"),
        ("git -C ../two reset --hard", "git reset"),
    ]);
}

#[test]
fn gh_reads_and_does_nothing_else_for_a_sub_agent() {
    assert_free(&[
        "gh issue view 7 --comments",
        "gh issue list",
        "gh pr view 7 --json title,body",
        "gh pr diff 7",
        "gh -R one/two pr checks 7",
        "gh --repo one/two pr list",
        "gh api repos/one/two/issues --paginate --jq '.[].title'",
        "gh search prs harbor",
        "gh api -i repos/one/two -q .name -H 'Accept: text/plain'",
        "gh run view 7 --log",
        "gh status",
        "gh --version",
        "gh pr view 7 --json title | head -3",
        "echo gh pr merge 7",
    ]);
    assert_reserved(&[
        ("gh pr merge 7", "gh pr merge"),
        ("gh pr checkout 7", "gh pr checkout"),
        ("gh pr create --title x", "gh pr create"),
        ("gh -R one/two issue comment 7 --body x", "gh issue comment"),
        ("gh api -X DELETE repos/one/two", "gh api"),
        ("gh api repos/one/two -fbody=x", "gh api"),
        ("gh api graphql --field query=x", "gh api"),
        ("gh api -iX DELETE repos/one/two", "gh api"),
        ("gh api -iiXDELETE repos/one/two", "gh api"),
        ("gh api -if body=x repos/one/two", "gh api"),
        ("gh api repos/one/two --method=PATCH", "gh api"),
        ("gh api repos/one/two --input body.json", "gh api"),
        ("gh api repos/one/two -H 'X-HTTP-Method-Override: PATCH'", "gh api"),
        ("gh auth status --show-token", "gh auth status"),
        ("gh auth token", "gh auth token"),
        ("gh run download 7", "gh run download"),
        ("gh secret set NAME", "gh secret set"),
        ("gh alias set x y", "gh alias set"),
        ("ls | xargs gh issue close", "gh issue close"),
        ("chronic gh.exe pr merge 7", "gh pr merge"),
    ]);
}

#[test]
fn a_posix_shell_takes_one_word_as_its_script_and_the_words_after_it_as_arguments() {
    assert_reserved(&[("bash -c 'git push' origin", "git push")]);
    assert_free(&["bash -c 'git' push"]);
}

#[test]
fn a_quote_a_dash_a_hash_and_a_backslash_are_read_as_their_shell_reads_them() {
    let rows = [
        ("Bash", "\"gi\"\"t\" push", Some("git push")),
        ("Bash", "\"g\\it\" push", None),
        ("Bash", "echo a#; git push", Some("git push")),
        ("Bash", "echo \u{201c}; git push", Some("git push")),
        ("Bash", "cat <<EOF\n\"; git push\nEOF", None),
        ("PowerShell", "echo \u{2018}; git push;\u{2019}", None),
        ("PowerShell", "git \u{2013}\u{2013}git-dir=.git log", Some("git --git-dir")),
        ("PowerShell", "echo \\\"; git push; \"", None),
        ("PowerShell", "echo \"a\\\"; git push", Some("git push")),
    ];
    for (tool, command, what) in rows {
        assert_eq!(ran_by(tool, command), what.map(reserved), "{tool} {command}");
    }
}

#[test]
fn a_bare_word_sets_a_variable_of_git_only_after_the_environment_and_an_equals_sign_or_for_a_setter() {
    let rows: [(&[&str], bool); 5] = [
        (&["GIT_DIR"], false),
        (&["GIT_DIR", "=", "x"], false),
        (&["$env:GIT_DIR", "x"], false),
        (&["$env:GIT_DIR", "=", "x"], true),
        (&["GIT_DIR=x"], true),
    ];
    for (said, sets) in rows {
        let words: Vec<String> = said.iter().map(|word| (*word).to_owned()).collect();
        assert_eq!(git_set(&words, GitWords::Leading, Tongue::PowerShell), sets, "{said:?}");
    }
}

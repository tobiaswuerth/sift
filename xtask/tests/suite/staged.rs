use tempfile::tempdir;
use xtask::private::{LISTED, MISSING};
use xtask::staged::{self, PARTIAL, UNTRACKED};

use crate::{Tested, put};

fn git(root: &std::path::Path, arguments: &[&str]) -> std::io::Result<()> {
    let status = crate::git(root).args(arguments).status()?;
    if status.success() { Ok(()) } else { Err(std::io::Error::other(format!("git {} failed", arguments.join(" ")))) }
}

#[test]
fn what_is_staged_is_read_for_private_words_names_and_changes_beside_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    assert!(staged::faults(root).first().is_some_and(|fault| fault.starts_with(xtask::private::UNVERSIONED)));
    crate::repository(root)?;
    assert_eq!(staged::faults(root), [MISSING]);
    put(root, ".git/info/private", "hidden name\n")?;
    assert_eq!(staged::faults(root), Vec::<String>::new());
    put(root, "docs/page.md", "Written by Hidden Name.")?;
    put(root, "docs/hidden name.md", "a plain page")?;
    put(root, "docs/half.md", "first")?;
    git(root, &["add", "docs"])?;
    put(root, "docs/page.md", "Written by nobody.")?;
    put(root, "docs/half.md", "first and second")?;
    let mut found = staged::faults(root);
    found.sort();
    assert_eq!(
        found,
        [
            format!("docs/half.md {PARTIAL}"),
            format!("docs/hidden name.md: its name holds private word 1 {LISTED}"),
            format!("docs/page.md as staged holds private word 1 {LISTED}"),
            format!("docs/page.md {PARTIAL}"),
        ]
    );
    Ok(())
}

#[test]
fn while_something_is_staged_every_file_the_commit_would_not_hold_as_it_lies_here_is_named() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, ".gitignore", "/target\n*.log\n")?;
    for path in ["crates/one/src/caller.rs", "crates/one/src/called.rs", "crates/one/src/gone.rs", "docs/lost.md"] {
        put(root, path, "before")?;
    }
    git(root, &["add", "."])?;
    git(root, &["-c", "user.name=nobody", "-c", "user.email=nobody@example.org", "commit", "-qm", "one"])?;
    put(root, "crates/one/src/called.rs", "changed and not staged")?;
    put(root, "crates/one/src/fresh.rs", "never added")?;
    put(root, "crates/one/src/built.log", "ignored")?;
    put(root, "target/debug/built", "build output")?;
    std::fs::remove_file(root.join("docs/lost.md"))?;
    assert_eq!(staged::faults(root), Vec::<String>::new());
    let beside = |found: &[&str]| -> Vec<String> {
        let changed = ["crates/one/src/called.rs", "docs/lost.md"].iter().map(|path| format!("{path} {PARTIAL}"));
        let untracked = found.iter().map(|path| format!("{path} {UNTRACKED}"));
        changed.chain(untracked).collect()
    };
    git(root, &["rm", "-q", "--cached", "crates/one/src/gone.rs"])?;
    assert_eq!(staged::faults(root), beside(&["crates/one/src/fresh.rs", "crates/one/src/gone.rs"]));
    git(root, &["reset", "-q"])?;
    put(root, "crates/one/src/caller.rs", "calls what is fresh")?;
    git(root, &["add", "crates/one/src/caller.rs"])?;
    assert_eq!(staged::faults(root), beside(&["crates/one/src/fresh.rs"]));
    git(root, &["add", "--all"])?;
    assert_eq!(staged::faults(root), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_public_file_is_refused_for_a_word_that_is_not_its_own_in_the_tree_and_as_staged() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, "LICENSE", "Copyright Hidden Name")?;
    put(root, "crates/model/src/provided.rs", "hidden name/sift-model")?;
    put(root, "crates/model/src/offered.rs", "hidden name/sift-model")?;
    git(root, &["add", "."])?;
    let files = ["LICENSE", "crates/model/src/offered.rs", "crates/model/src/provided.rs"];
    let named = |how: &str| files.map(|file| format!("{file}{how} holds private word 1 {LISTED}"));
    assert_eq!(staged::faults(root), named(" as staged"));
    assert_eq!(xtask::private::faults(root), named(""));
    Ok(())
}

#[test]
fn a_repository_whose_index_git_cannot_read_is_named_by_both_checks() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, ".git/index", "not an index")?;
    let shown = staged::faults(root);
    assert_eq!(shown.len(), 1);
    assert!(shown.first().is_some_and(|fault| fault.starts_with("git cannot show the staged files: git diff")));
    let listed = xtask::private::faults(root);
    assert_eq!(listed.len(), 1);
    assert!(
        listed
            .first()
            .is_some_and(|fault| fault.starts_with(&format!("{}: git ls-files", xtask::private::UNVERSIONED)))
    );
    let step = xtask::steps::Step { name: "staged", check: xtask::steps::Check::Told(xtask::steps::Told::Staged) };
    let heard = crate::heard(|say| step.passed(root, say));
    assert_eq!(heard.said, shown);
    Ok(())
}

#[test]
fn what_git_would_not_show_is_named_while_something_is_staged() -> Tested {
    use xtask::staged::{OTHER_ENDS, UNWATCHED};
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, ".gitattributes", "* text=auto eol=lf\n")?;
    for path in ["docs/watched.md", "docs/ends.md", "docs/plain.md"] {
        put(root, path, "one\ntwo\n")?;
    }
    git(root, &["add", "."])?;
    git(root, &["-c", "user.name=nobody", "-c", "user.email=nobody@example.org", "commit", "-qm", "one"])?;
    git(root, &["update-index", "--assume-unchanged", "docs/watched.md"])?;
    put(root, "docs/watched.md", "changed and unseen\n")?;
    std::fs::write(root.join("docs/ends.md"), "one\r\ntwo\r\n")?;
    put(root, ".git/info/exclude", "hidden.md\n")?;
    put(root, "docs/hidden.md", "ignored by the checkout alone\n")?;
    assert_eq!(staged::faults(root), Vec::<String>::new());
    put(root, "docs/plain.md", "one\ntwo\nthree\n")?;
    git(root, &["add", "docs/plain.md"])?;
    let mut found = staged::faults(root);
    found.sort();
    assert_eq!(
        found,
        [
            format!("docs/ends.md {OTHER_ENDS}"),
            format!("docs/hidden.md {UNTRACKED}"),
            format!("docs/watched.md {UNWATCHED}"),
        ]
    );
    git(root, &["update-index", "--no-assume-unchanged", "docs/watched.md"])?;
    git(root, &["update-index", "--skip-worktree", "docs/watched.md"])?;
    assert!(staged::faults(root).contains(&format!("docs/watched.md {UNWATCHED}")));
    Ok(())
}

#[test]
fn a_staged_change_of_what_a_path_is_gets_read_like_any_other() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, "docs/page.md", "a plain page")?;
    git(root, &["add", "docs"])?;
    crate::snapshot(root)?;
    assert_eq!(staged::faults(root), Vec::<String>::new());
    put(root, "docs/aim.txt", "by Hidden Name")?;
    let hashed = crate::git(root).args(["hash-object", "-w", "docs/aim.txt"]).output()?;
    std::fs::remove_file(root.join("docs/aim.txt"))?;
    let entry = format!("120000,{},docs/page.md", String::from_utf8_lossy(&hashed.stdout).trim());
    git(root, &["update-index", "--cacheinfo", &entry])?;
    let kinds = crate::git(root).args(["diff", "--cached", "--name-status"]).output()?;
    assert_eq!(String::from_utf8_lossy(&kinds.stdout), "T\tdocs/page.md\n");
    let mut found = staged::faults(root);
    found.sort();
    assert_eq!(found.first(), Some(&format!("docs/page.md as staged holds private word 1 {LISTED}")));
    Ok(())
}

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use xtask::commits::{Logs, MANY_PARENTS, Stored, UNSHOWN, log_faults, stored};
use xtask::private::LISTED;
use xtask::pushes::{DEEP_TAG, LEAKING, UNBARRED, told};
use xtask::staged::{PARTIAL, UNCOMMITTED, UNTRACKED, UNWATCHED};
use xtask::stamp::{self, Sight};

use crate::pushes::{commit, made, named, pushed, pushed_faults, repository};
use crate::{Tested, put};

const NOBODY: &str = "0000000000000000000000000000000000000000";

fn barred(root: &Path) -> Tested {
    stamp::stamp(root, &Sight::taken(root, &crate::judge())?)?;
    Ok(())
}

fn tagged(root: &Path, name: &str, message: &str, behind: &str) -> Result<String, Box<dyn std::error::Error>> {
    assert!(made(root).args(["tag", "--annotate", name, "--message", message, behind]).status()?.success());
    let pushed_as = format!("refs/tags/{name}");
    Ok(pushed(&pushed_as, &named(root, &pushed_as)?))
}

#[test]
fn a_secret_in_a_message_or_in_the_text_of_a_tag_is_handed_to_the_scan() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let plain = commit(root, "a page")?;
    barred(root)?;
    assert_eq!(pushed_faults(root, &pushed("refs/heads/main", &plain), "git"), Vec::<String>::new());
    let handed = fs::read_to_string(root.join(".git/handed"))?;
    assert_eq!(handed.split_once("\n\n").map(|(_, message)| message), Some("    a page\n\0"));
    let release = tagged(root, "v1", "a release\n\nwith a hidden-key in it", "HEAD")?;
    assert_eq!(pushed_faults(root, &release, "git"), [LEAKING]);
    let tagged = fs::read_to_string(root.join(".git/handed"))?;
    assert_eq!(tagged.rsplit_once("\n\na release").map(|(_, text)| text), Some("\n\nwith a hidden-key in it\n"));
    assert_eq!(crate::private::scans(root)?, [""; 0]);
    let keyed = commit(root, "another page\n\nits message holds a hidden-key")?;
    barred(root)?;
    assert_eq!(pushed_faults(root, &pushed("refs/heads/main", &keyed), "git"), [LEAKING]);
    Ok(())
}

fn found_behind(deeper: usize) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    commit(root, "a page")?;
    barred(root)?;
    tagged(root, "inner", "by Hidden Name", "HEAD")?;
    let (mut outermost, mut line) = ("outer".to_owned(), tagged(root, "outer", "nothing to see", "inner")?);
    for depth in 0..deeper {
        let name = format!("deep{depth}");
        line = tagged(root, &name, "nothing to see", &outermost)?;
        outermost = name;
    }
    Ok(pushed_faults(root, &line, "git"))
}

fn held_by(name: &str) -> [String; 1] {
    [format!("the tag refs/tags/{name} holds private word 1 {LISTED}")]
}

#[test]
fn a_tag_behind_a_tag_is_read() -> Tested {
    assert_eq!(found_behind(0)?, held_by("outer"));
    Ok(())
}

#[test]
fn a_chain_of_tags_as_long_as_is_followed_is_read_to_its_end() -> Tested {
    assert_eq!(found_behind(6)?, held_by("deep5"));
    Ok(())
}

#[test]
fn a_chain_of_tags_longer_than_is_followed_is_refused() -> Tested {
    let unread = format!("what is pushed cannot be read, so it was not checked: refs/tags/deep6 {DEEP_TAG}");
    assert_eq!(found_behind(7)?, [unread]);
    Ok(())
}

#[test]
fn a_merge_of_more_than_two_parents_is_refused_by_its_name() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "one.md", "one\n")?;
    let base = commit(root, "one")?;
    for (side, file) in [("left", "two.md"), ("right", "three.md")] {
        assert!(crate::git(root).args(["switch", "--quiet", "--create", side, &base]).status()?.success());
        put(root, file, "more\n")?;
        commit(root, side)?;
    }
    assert!(crate::git(root).args(["switch", "--quiet", "--detach", &base]).status()?.success());
    put(root, "four.md", "more\n")?;
    let own = commit(root, "a third line")?;
    let unbarred = format!("refs/heads/main {UNBARRED}");
    assert!(made(root).args(["merge", "--quiet", "--no-edit", "--no-ff", "left"]).status()?.success());
    let two = pushed("refs/heads/main", &named(root, "HEAD")?);
    assert_eq!(pushed_faults(root, &two, "git"), std::slice::from_ref(&unbarred));
    assert!(made(root).args(["reset", "--quiet", "--hard", &own]).status()?.success());
    let parents = ["-p", "HEAD", "-p", "left", "-p", "right", "-m", "three in one"];
    let tree = named(root, "HEAD:")?;
    let joined = made(root).arg("commit-tree").args(parents).arg(tree).output()?;
    let merged = String::from_utf8(joined.stdout)?.trim().to_owned();
    assert!(made(root).args(["update-ref", "HEAD", &merged]).status()?.success());
    let found = pushed_faults(root, &pushed("refs/heads/main", &merged), "git");
    assert_eq!(found, [format!("commit {merged} {MANY_PARENTS}"), unbarred]);
    Ok(())
}

struct Committed {
    folder: TempDir,
    lines: String,
}

impl Committed {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let folder = repository()?;
        put(folder.path(), "docs/page.md", "one\n")?;
        let lines = pushed("refs/heads/main", &commit(folder.path(), "a page")?);
        Ok(Self { folder, lines })
    }

    fn found(&self) -> Vec<String> {
        pushed_faults(self.folder.path(), &self.lines, "git")
    }
}

fn unrested(what: &str) -> [String; 2] {
    [format!("refs/heads/main {UNBARRED}"), what.to_owned()]
}

#[test]
fn a_push_from_a_tree_that_changed_after_the_bar_passed_on_it_is_refused_and_names_the_file() -> Tested {
    let own = Committed::new()?;
    barred(own.folder.path())?;
    assert_eq!(own.found(), Vec::<String>::new());
    put(own.folder.path(), "docs/page.md", "changed\n")?;
    assert_eq!(own.found(), unrested(&format!("docs/page.md {PARTIAL}")));
    Ok(())
}

#[test]
fn a_push_from_a_tree_that_holds_a_change_is_refused_though_the_bar_passed_on_it_also_once_it_is_staged() -> Tested {
    let own = Committed::new()?;
    let root = own.folder.path();
    put(root, "docs/page.md", "changed\n")?;
    barred(root)?;
    assert_eq!(own.found(), unrested(&format!("docs/page.md {PARTIAL}")));
    assert!(crate::git(root).args(["add", "docs/page.md"]).status()?.success());
    barred(root)?;
    assert_eq!(own.found(), unrested(&format!("docs/page.md {UNCOMMITTED}")));
    Ok(())
}

#[test]
fn a_push_from_a_tree_with_a_file_that_git_does_not_know_is_refused_though_the_bar_passed_on_it() -> Tested {
    let own = Committed::new()?;
    put(own.folder.path(), "docs/new.md", "not committed\n")?;
    barred(own.folder.path())?;
    assert_eq!(own.found(), unrested(&format!("docs/new.md {UNTRACKED}")));
    Ok(())
}

#[test]
fn a_push_from_a_tree_with_a_file_that_git_is_told_not_to_watch_is_refused_until_it_is_watched_again() -> Tested {
    let own = Committed::new()?;
    let root = own.folder.path();
    assert!(crate::git(root).args(["update-index", "--assume-unchanged", "docs/page.md"]).status()?.success());
    barred(root)?;
    assert_eq!(own.found(), unrested(&format!("docs/page.md {UNWATCHED}")));
    assert!(crate::git(root).args(["update-index", "--no-assume-unchanged", "docs/page.md"]).status()?.success());
    barred(root)?;
    assert_eq!(own.found(), Vec::<String>::new());
    Ok(())
}

#[test]
fn what_is_pushed_is_named_by_the_ref_it_goes_to_and_that_name_is_searched() -> Tested {
    let lines =
        format!("a name with blanks 12ab refs/heads/a {NOBODY}\nrefs/notes/commits 34cd refs/heads/plain {NOBODY}\n");
    let read: Vec<_> = told(&lines).into_iter().flatten().map(|one| format!("{} {}", one.name, one.tip)).collect();
    assert_eq!(read, ["refs/heads/a 12ab", "refs/heads/plain 34cd"]);
    let folder = repository()?;
    let root = folder.path();
    put(root, ".git/info/private", "hidden name\nharbourside\n")?;
    put(root, "docs/page.md", "one\n")?;
    let tip = commit(root, "a page")?;
    barred(root)?;
    let renamed = format!("refs/heads/main {tip} refs/heads/harbourside {NOBODY}\n");
    let named_so = format!("the name refs/heads/harbourside holds private word 2 {LISTED}");
    assert_eq!(pushed_faults(root, &renamed, "git"), [named_so]);
    assert!(made(root).args(["notes", "add", "--message", "a note"]).status()?.success());
    let notes = named(root, "refs/notes/commits")?;
    let as_branch = format!("refs/notes/commits {notes} refs/heads/notes {NOBODY}\n");
    assert_eq!(pushed_faults(root, &as_branch, "git"), [format!("refs/heads/notes {UNBARRED}")]);
    let as_notes = format!("refs/notes/commits {notes} refs/notes/commits {NOBODY}\n");
    assert_eq!(pushed_faults(root, &as_notes, "git"), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_stored_commit_gives_who_made_it_its_text_and_how_many_parents_it_has() {
    let raw = b"tree 11\nparent 22\nparent 33\nauthor Ada <ada@example.org> 1 +0000\n\
                committer Bo <bo@example.org> 2 +0000\nmergetag object 33\n type commit\n tag v1\n tagger Cy <cy@example.org> 3 \
                +0000\n \n by Hidden Name\ngpgsig -----BEGIN\n parent of nothing\n -----END\nencoding ISO-8859-1\nparental \
                advice\n\n    a title\nparent 44\n";
    let Stored { makers, text, parents } = stored(raw);
    assert_eq!(parents, 2);
    let made_by = "author Ada <ada@example.org> 1 +0000\ncommitter Bo <bo@example.org> 2 +0000\ntagger Cy <cy@example.org> 3 \
                   +0000\n";
    assert_eq!(String::from_utf8_lossy(&makers), made_by);
    let said = "type commit\ntag v1\n\nby Hidden Name\nparental advice\n    a title\nparent 44\n\n";
    assert_eq!(String::from_utf8_lossy(&text), said);
    let empty = stored(b"");
    assert_eq!((empty.makers, empty.text, empty.parents), (Vec::new(), Vec::new(), 0));
}

#[test]
fn a_commit_is_read_from_its_bytes_and_one_that_git_did_not_show_is_a_fault() {
    let stored = b"ab12\ntree 1\nauthor Ad\xe9 <ada@example.org> 1 +0000\n\n    caf\xe9 by Hidden Name\n\0\
                   cd34\ntree 2\nparent 1\nauthor Ada <ada@example.org> 1 +0000\n\n    a title\n\0";
    let patches = b"\x01ab12\n\ndiff --git a/one.md b/one.md\n--- a/one.md\n+++ b/one.md\n@@ -1 +1 @@\n+caf\xe9\n";
    let logs = Logs { stored, patches, names: b"\x01ab12\n\ncaf\xe9 hidden name.md\n" };
    let words = ["hidden name".to_owned()];
    let adds =
        |place: &str| format!("commit ab12 adds private word 1 {LISTED}, in {place}: {}", xtask::commits::REWRITE);
    assert_eq!(
        log_faults(&logs, &words),
        [adds("the name of caf\u{fffd} hidden name.md"), adds("its message"), format!("commit cd34 {UNSHOWN}")]
    );
}

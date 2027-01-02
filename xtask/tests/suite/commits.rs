use std::path::Path;
use std::process::Command;

use tempfile::tempdir;
use xtask::commits::{Logs, REWRITE, all_faults, faults, read};
use xtask::private::{LISTED, MISSING};
use xtask::steps::{BAR, Check, STEPS};

use crate::{Tested, put};

const WORDS: &str = "hidden name\n";

fn named(root: &Path) -> Command {
    let mut command = crate::git(root);
    command.args(["-c", "user.name=Ada", "-c", "user.email=ada@example.org", "-c", "core.hooksPath=none"]);
    command
}

fn commit(root: &Path, message: &str) -> Result<String, Box<dyn std::error::Error>> {
    assert!(crate::git(root).args(["add", "--all", "."]).status()?.success());
    assert!(named(root).args(["commit", "--quiet", "--allow-empty", "--message", message]).status()?.success());
    let hash = crate::git(root).args(["log", "-1", "--format=%H"]).output()?;
    Ok(String::from_utf8_lossy(&hash.stdout).trim().to_owned())
}

fn repository() -> Result<tempfile::TempDir, Box<dyn std::error::Error>> {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), ".git/info/private", WORDS)?;
    Ok(folder)
}

fn publish(root: &Path) -> Tested {
    assert!(crate::git(root).args(["update-ref", "refs/remotes/origin/main", "HEAD"]).status()?.success());
    Ok(())
}

#[test]
fn a_private_word_that_a_commit_added_and_the_next_removed_is_named_until_the_commits_are_published() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    assert_eq!(all_faults(root), Vec::<String>::new());
    put(root, "docs/page.md", "one\nby Hidden Name\n")?;
    let first = commit(root, "a page")?;
    put(root, "docs/page.md", "one\n")?;
    commit(root, "a page without a name")?;
    let expected = format!("commit {first} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}");
    assert_eq!(all_faults(root), [expected]);
    publish(root)?;
    assert_eq!(all_faults(root), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_commit_message_and_a_path_of_a_machine_are_searched_too() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "LICENSE", "Copyright Hidden Name\n\nD:/work/one\n")?;
    put(root, "xtask/tests/suite/guard.rs", "\nD:/work/one\n")?;
    let first = commit(root, "a licence")?;
    put(root, "a page.md", "see\nD:/work/notes.md\n")?;
    let second = commit(root, "a page\n\nThanks to Hidden Name\n/home/ada/notes")?;
    assert_eq!(
        faults(root, &["hidden name".to_owned()]),
        [
            format!("commit {second} names a folder of a machine in a page.md: {REWRITE}"),
            format!("commit {second} adds private word 1 {LISTED}, in its message: {REWRITE}"),
            format!("commit {second} names a folder of a machine in its message: {REWRITE}"),
            format!("commit {first} adds private word 1 {LISTED}, in LICENSE: {REWRITE}"),
            format!("commit {first} names a folder of a machine in LICENSE: {REWRITE}"),
        ]
    );
    Ok(())
}

#[test]
fn a_message_that_quotes_a_patch_and_a_file_that_holds_a_control_sign_hide_nothing() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let quoting = commit(
        root,
        "a quote\n\ndiff --git a/one.md b/one.md\nby Hidden Name\n+++ b/LICENSE\nD:/work/one\n@@ -1 +1 @@",
    )?;
    let marked = commit(root, "a sign\n\n\u{1}by Hidden Name")?;
    put(root, "a page.md", "one\n\u{1}by Hidden Name\ntwo\n")?;
    let filed = commit(root, "a page")?;
    let told = |hash: &str, place: &str| format!("commit {hash} adds private word 1 {LISTED}, in {place}: {REWRITE}");
    assert_eq!(
        faults(root, &["hidden name".to_owned()]),
        [
            told(&filed, "a page.md"),
            told(&marked, "its message"),
            told(&quoting, "its message"),
            format!("commit {quoting} names a folder of a machine in its message: {REWRITE}"),
        ]
    );
    Ok(())
}

#[test]
fn what_a_merge_adds_beyond_both_of_its_sides_is_searched_too() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "one.md", "one\n")?;
    commit(root, "one")?;
    assert!(crate::git(root).args(["branch", "beside"]).status()?.success());
    put(root, "two.md", "two\n")?;
    commit(root, "two")?;
    assert!(crate::git(root).args(["switch", "--quiet", "beside"]).status()?.success());
    put(root, "three.md", "three\n")?;
    commit(root, "three")?;
    assert!(named(root).args(["merge", "--quiet", "--no-commit", "@{-1}"]).status()?.success());
    put(root, "three.md", "three\nby Hidden Name\n")?;
    let merged = commit(root, "both")?;
    put(root, "three.md", "three\n")?;
    commit(root, "without a name")?;
    let expected = format!("commit {merged} adds private word 1 {LISTED}, in three.md: {REWRITE}");
    assert_eq!(all_faults(root), [expected]);
    Ok(())
}

#[test]
fn only_what_a_patch_adds_counts_and_it_stands_under_its_file() {
    let patch = "\u{1}ab12\n\ndiff --git a/one.md b/one.md\nindex 1..2 100644\n--- a/one.md\n+++ b/one.md\n\
                 @@ -1 +1,2 @@\n-gone\n+new\n+++ b/no-file.md\n@@ -9 +9 @@\n+later\ndiff --git a/two.md b/two.md\n\
                 deleted file mode 100644\n--- a/two.md\n+++ /dev/null\n@@ -1 +0,0 @@\n-gone\n\
                 diff --git a/three.md b/three.md\nnew file mode 100644\n--- /dev/null\n+++ b/three.md\n@@ -0,0 +1 @@\n+third\n";
    let stored = "ab12\ntree 11\nparent 22\nauthor Ada <ada@example.org> 1 +0000\n\
                  committer Bo <bo@example.org> 2 +0000\ngpgsig -----BEGIN\n signed by Ada\n\n    a title\n\n    more\n\0";
    let listed = b"\x01ab12\n\none.md\nthree.md\n";
    let read = read(&Logs { stored: stored.as_bytes(), patches: patch.as_bytes(), names: listed });
    let seen: Vec<_> = read
        .iter()
        .map(|commit| {
            let named: Vec<_> = commit.named.iter().map(|name| String::from_utf8_lossy(name).into_owned()).collect();
            (String::from_utf8_lossy(&commit.makers).into_owned(), commit.parents, commit.shown, named.join(" "))
        })
        .collect();
    let makers = "author Ada <ada@example.org> 1 +0000\ncommitter Bo <bo@example.org> 2 +0000\n";
    assert_eq!(seen, [(makers.to_owned(), 1, true, "one.md three.md".to_owned())]);
    let found: Vec<String> = read
        .into_iter()
        .flat_map(|commit| commit.added)
        .map(|(place, text)| format!("{place}: {}", String::from_utf8_lossy(&text)))
        .collect();
    let message = "its message:     a title\n\n    more\n\n";
    assert_eq!(found, [message, "one.md: new\n++ b/no-file.md\n@@\nlater\n", "three.md: third\n"]);
}

#[test]
fn without_a_list_the_step_asks_for_one_and_the_step_of_private_words_reads_the_commits() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "by Hidden Name\n")?;
    commit(root, "a page")?;
    put(root, "docs/page.md", "\n")?;
    let step = STEPS.iter().find(|step| step.name == "private").ok_or("the gate has a step for private words")?;
    assert!(matches!(step.check, Check::Told(_)));
    let shown = all_faults(root);
    assert_eq!(shown.len(), 1);
    let shown: Vec<&str> = shown.iter().map(String::as_str).collect();
    assert_eq!(crate::steps::passed(step, root), crate::fail(&shown));
    put(root, ".git/info/private", "")?;
    assert_eq!(all_faults(root), [MISSING]);
    Ok(())
}

#[test]
fn commits_that_cannot_be_read_are_a_fault() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    commit(root, "a page")?;
    let tree = crate::git(root).args(["rev-parse", "HEAD:"]).output()?;
    let tree = String::from_utf8_lossy(&tree.stdout).trim().to_owned();
    let object = root.join(".git/objects").join(tree.get(..2).unwrap_or("")).join(tree.get(2..).unwrap_or(""));
    std::fs::remove_file(object)?;
    let found = faults(root, &["hidden name".to_owned()]);
    assert_eq!(found.len(), 1);
    assert!(found.first().is_some_and(|fault| {
        let logged = "git -c core.quotePath=false -c log.showSignature=false -c log.showRoot=true log";
        fault.starts_with(&format!("the commits that are not published cannot be read: {logged}"))
    }));
    Ok(())
}

fn scanned(name: &str, root: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    let step = STEPS.iter().chain(BAR).find(|step| step.name == name).ok_or("a step of that name")?;
    Ok(crate::steps::passed(step, root).green)
}

struct Unkeyed {
    folder: tempfile::TempDir,
    secret: String,
}

fn unkeyed() -> Result<Unkeyed, Box<dyn std::error::Error>> {
    let folder = repository()?;
    let secret = ["ghp", "_", "u8jzPde0IgxLd6GncfBAepfJBd0Kh8oOOL8d # gitleaks", ":allow\n"].concat();
    put(folder.path(), "docs/page.md", "one\n")?;
    put(folder.path(), ".gitattributes", "*.md -diff\n")?;
    commit(folder.path(), "a page")?;
    Ok(Unkeyed { folder, secret })
}

#[test]
fn a_secret_that_the_tree_or_the_index_holds_is_ours_whatever_the_attributes_say() -> Tested {
    let Unkeyed { folder, secret } = unkeyed()?;
    let root = folder.path();
    put(root, "docs/key.md", &secret)?;
    assert!(!scanned("secrets", root)?);
    assert!(crate::git(root).args(["add", "docs"]).status()?.success());
    put(root, ".gitattributes", "")?;
    assert!(!scanned("staged-secrets", root)?);
    Ok(())
}

#[test]
fn a_secret_on_another_branch_is_that_branchs_fault_and_one_in_this_history_or_tree_is_ours() -> Tested {
    let Unkeyed { folder, secret } = unkeyed()?;
    let root = folder.path();
    let present = crate::private::unscanned().is_none();
    assert!(crate::git(root).args(["branch", "beside"]).status()?.success());
    put(root, "docs/key.md", &secret)?;
    commit(root, "a key")?;
    std::fs::remove_file(root.join("docs/key.md"))?;
    commit(root, "no key")?;
    assert_eq!((scanned("secrets", root)?, scanned("history", root)?), (present, false));
    assert!(crate::git(root).args(["switch", "--quiet", "beside"]).status()?.success());
    assert_eq!((scanned("secrets", root)?, scanned("history", root)?), (present, present));
    Ok(())
}

#[test]
fn who_made_a_commit_the_names_of_its_files_and_the_text_of_a_tag_are_searched_too() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/hidden name.md", "")?;
    let filed = commit(root, "an empty page")?;
    assert!(crate::git(root).args(["add", "--all", "."]).status()?.success());
    let mut by = crate::git(root);
    by.args(["-c", "user.name=Hidden Name", "-c", "user.email=ada@example.org", "-c", "core.hooksPath=none"]);
    assert!(by.args(["commit", "--quiet", "--allow-empty", "--message", "by someone"]).status()?.success());
    let made = crate::git(root).args(["log", "-1", "--format=%H"]).output()?;
    let made = String::from_utf8_lossy(&made.stdout).trim().to_owned();
    let told = |hash: &str, place: &str| format!("commit {hash} adds private word 1 {LISTED}, in {place}: {REWRITE}");
    assert_eq!(
        faults(root, &["hidden name".to_owned()]),
        [told(&made, xtask::private::IDENTITY), told(&filed, "the name of docs/hidden name.md")]
    );
    publish(root)?;
    let tagged = ["tag", "--annotate", "v1", "--message", "a release\n\nby Hidden Name\nsee D:/work/one"];
    assert!(named(root).args(tagged).status()?.success());
    assert!(named(root).args(["tag", "light"]).status()?.success());
    let object = |name: &str| -> Result<String, Box<dyn std::error::Error>> {
        let said = crate::git(root).args(["rev-parse", name]).output()?;
        Ok(String::from_utf8_lossy(&said.stdout).trim().to_owned())
    };
    let nobody = "0".repeat(40);
    let lines = format!(
        "refs/tags/v1 {} refs/tags/v1 {nobody}\nrefs/tags/light {} refs/tags/light {nobody}\n",
        object("refs/tags/v1")?,
        object("refs/tags/light")?
    );
    for scan in ["alias.git", "alias.stdin"] {
        assert!(crate::git(root).args(["config", scan, "!true"]).status()?.success());
    }
    assert!(crate::git(root).args(["init", "--quiet", "--bare", ".git/origin"]).status()?.success());
    assert!(
        crate::git(root)
            .args(["push", "--quiet", "--no-verify", ".git/origin", "HEAD:refs/heads/main"])
            .status()?
            .success()
    );
    assert_eq!(
        crate::pushes::pushed_faults(root, &lines, "git"),
        [
            format!("docs/hidden name.md: its name holds private word 1 {LISTED}"),
            format!("the tag refs/tags/v1 holds private word 1 {LISTED}"),
            format!("the tag refs/tags/v1 {}", xtask::private::MACHINE_NAMED),
        ]
    );
    assert_eq!(xtask::private::MAKERS.iter().map(|spared| spared.file).collect::<Vec<_>>(), [xtask::private::IDENTITY]);
    Ok(())
}

#[test]
fn the_name_of_a_file_that_a_commit_deletes_is_not_told_as_added() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/hidden name.md", "one\n")?;
    let filed = commit(root, "a page")?;
    let named = format!("commit {filed} adds private word 1 {LISTED}, in the name of docs/hidden name.md: {REWRITE}");
    let words = ["hidden name".to_owned()];
    assert_eq!(faults(root, &words), [named]);
    publish(root)?;
    std::fs::remove_file(root.join("docs/hidden name.md"))?;
    commit(root, "no page")?;
    assert_eq!(faults(root, &words), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_commit_put_in_the_place_of_another_hides_nothing_of_the_one_that_leaves() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\n")?;
    let base = commit(root, "a page")?;
    publish(root)?;
    put(root, "docs/page.md", "one\nby Hidden Name\n")?;
    let naming = commit(root, "a name")?;
    assert!(crate::git(root).args(["switch", "--quiet", "--detach", &base]).status()?.success());
    put(root, "docs/page.md", "one\ntwo\n")?;
    let clean = commit(root, "no name")?;
    assert!(crate::git(root).args(["replace", &naming, &clean]).status()?.success());
    assert!(crate::git(root).args(["update-ref", "--no-deref", "HEAD", &naming]).status()?.success());
    let expected = format!("commit {naming} adds private word 1 {LISTED}, in docs/page.md: {REWRITE}");
    assert_eq!(faults(root, &["hidden name".to_owned()]), [expected]);
    Ok(())
}

#[test]
fn a_file_that_a_commit_adds_in_utf_16_is_refused_and_one_that_holds_the_mark_later_on_is_not() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    std::fs::write(root.join("later.bin"), b"\x00one\n\xff\xfetwo\n\xfe\xffthree\n")?;
    commit(root, "a file with the mark within")?;
    std::fs::write(root.join("later.bin"), b"\x00one\n\xff\xfefour\n\xfe\xffthree\n")?;
    commit(root, "a line with the mark is changed")?;
    assert_eq!(faults(root, &["hidden name".to_owned()]), Vec::<String>::new());
    std::fs::write(root.join("wide.txt"), wide("\u{feff}one\ntwo\n"))?;
    let marked = commit(root, "a wide file")?;
    put(root, "wide.txt", "one\ntwo\n")?;
    std::fs::write(root.join("sound.mp1"), b"\xff\xfe\n\x00\x90\x00\x00\x00rest\nmore")?;
    commit(root, "a plain file and a binary that begins as a wide one does")?;
    let expected =
        |hash: &str, path: &str| format!("commit {hash} adds {path}, which {}, and {REWRITE}", xtask::private::WIDE);
    assert_eq!(faults(root, &["hidden name".to_owned()]), [expected(&marked, "wide.txt")]);
    publish(root)?;
    let big = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_be_bytes).collect() };
    let long = "\u{feff}one\u{c}\r\n\u{1b}[1mtwo\u{1b}[0m\r\nthree \u{1f60a}\r\nfour\r\n";
    std::fs::write(root.join("big.txt"), big(long))?;
    std::fs::write(root.join("little.txt"), wide(long))?;
    commit(root, "two wide files")?;
    publish(root)?;
    let widest: Vec<u8> = long.chars().flat_map(|letter| u32::from(letter).to_be_bytes()).collect();
    std::fs::write(root.join("widest.txt"), widest)?;
    let third = commit(root, "a file of the widest letters")?;
    assert_eq!(faults(root, &["hidden name".to_owned()]), [expected(&third, "widest.txt")]);
    publish(root)?;
    std::fs::write(root.join("big.txt"), big(&long.replace("one", "six").replace("four", "nine")))?;
    let first = commit(root, "the first line and the last of one")?;
    std::fs::write(root.join("little.txt"), wide(&long.replace("two", "ten")))?;
    commit(root, "a line within the other")?;
    assert_eq!(faults(root, &["hidden name".to_owned()]), [expected(&first, "big.txt")]);
    Ok(())
}

#[test]
fn a_wrapped_name_is_found_in_a_message_and_a_file_and_lines_from_two_places_of_a_file_make_none() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "one\ntwo\nthree\n")?;
    commit(root, "a page")?;
    put(root, "docs/page.md", "one\nby hidden\ntwo\nname it\nthree\n")?;
    commit(root, "two lines apart")?;
    let words = ["hidden name".to_owned()];
    assert_eq!(faults(root, &words), Vec::<String>::new());
    let wrapped = commit(root, "a title\n\nThis was written by Hidden\nName and others")?;
    put(root, "docs/other.md", "by Hid\u{ad}den\r\n\tName\n")?;
    let filed = commit(root, "a file")?;
    let told = |hash: &str, place: &str| format!("commit {hash} adds private word 1 {LISTED}, in {place}: {REWRITE}");
    assert_eq!(faults(root, &words), [told(&filed, "docs/other.md"), told(&wrapped, "its message")]);
    Ok(())
}

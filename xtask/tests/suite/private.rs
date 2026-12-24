use std::path::Path;

use tempfile::tempdir;
use xtask::machines::TRACED;
use xtask::private::{self, LISTED, MISSING, PUBLIC, UNVERSIONED};

use crate::{Tested, put};

fn git(root: &Path, arguments: &[&str]) -> Tested {
    let status = crate::git(root).args(arguments).status()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn a_folder_outside_git_and_a_repository_without_a_list_are_named() -> Tested {
    let folder = tempdir()?;
    let outside = private::faults(folder.path());
    assert_eq!(outside.len(), 1);
    assert!(outside.first().is_some_and(|fault| fault.starts_with(&format!("{UNVERSIONED}: git rev-parse"))));
    git(folder.path(), &["init", "--quiet"])?;
    assert_eq!(private::faults(folder.path()), [MISSING]);
    put(folder.path(), ".git/info/private", "\n   \n")?;
    assert_eq!(private::faults(folder.path()), [MISSING]);
    let list = folder.path().join(".git/info/private");
    let lock = crate::unreadable(&list)?;
    let why = crate::failure(std::fs::read(&list));
    let locked = private::faults(folder.path());
    assert_eq!(locked.len(), 1);
    assert!(locked.first().is_some_and(|fault| fault.ends_with(&format!("private cannot be read: {why}"))));
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_private_word_in_a_file_that_would_be_committed_is_named_by_its_number() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    git(root, &["init", "--quiet"])?;
    put(root, ".git/info/private", "Hidden Name\nsecret.example\n")?;
    put(root, ".gitignore", "ignored/\n")?;
    put(root, "docs/page.md", "Written by HIDDEN name.")?;
    put(root, "crates/one/src/lib.rs", "const MAIL: &str = \"someone@secret.example\";")?;
    put(root, "ignored/notes.md", "hidden name")?;
    put(root, "LICENSE", "Copyright hidden name")?;
    put(root, "gone.md", "hidden name")?;
    git(root, &["add", "gone.md"])?;
    std::fs::remove_file(root.join("gone.md"))?;
    let expected = [
        format!("crates/one/src/lib.rs holds private word 2 {LISTED}"),
        format!("docs/page.md holds private word 1 {LISTED}"),
    ];
    let mut faults = private::faults(root);
    faults.sort();
    assert_eq!(faults, expected);
    assert_eq!(PUBLIC, ["LICENSE", "crates/model/src/provided.rs"]);
    let file = root.join("docs/page.md");
    let lock = crate::unreadable(&file)?;
    let why = crate::failure(std::fs::read(&file));
    let mut locked = private::faults(root);
    locked.sort();
    assert_eq!(
        locked,
        [format!("crates/one/src/lib.rs holds private word 2 {LISTED}"), format!("docs/page.md cannot be read: {why}")]
    );
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_file_name_or_a_commit_message_that_holds_a_private_word_is_named() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    git(root, &["init", "--quiet"])?;
    assert_eq!(xtask::private::message_faults(root, "any text"), [MISSING]);
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, "docs/Hidden Name notes.md", "plain")?;
    assert_eq!(private::faults(root), [format!("docs/Hidden Name notes.md: its name holds private word 1 {LISTED}")]);
    assert_eq!(
        xtask::private::message_faults(root, "Thanks to Hidden Name"),
        [format!("the commit message holds private word 1 {LISTED}")]
    );
    assert_eq!(xtask::private::message_faults(root, "A plain message"), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_path_of_a_machine_is_named_by_its_line_in_the_tree_and_as_staged() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, "docs/page.md", "plain\nD:/work/notes.md")?;
    git(root, &["add", "docs"])?;
    let expected = [format!("docs/page.md:2: {TRACED}")];
    assert_eq!(private::faults(root), expected);
    assert_eq!(xtask::staged::faults(root), expected);
    Ok(())
}

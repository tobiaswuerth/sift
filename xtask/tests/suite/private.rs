use std::path::Path;
use std::process::Command;

use tempfile::tempdir;
use xtask::private::{self, LISTED, MISSING, PUBLIC, UNVERSIONED};

use crate::{Tested, put};

fn git(root: &Path, arguments: &[&str]) -> Tested {
    let status = Command::new("git").args(arguments).current_dir(root).status()?;
    assert!(status.success());
    Ok(())
}

#[test]
fn a_folder_outside_git_and_a_repository_without_a_list_are_named() -> Tested {
    let folder = tempdir()?;
    assert_eq!(private::faults(folder.path()), [UNVERSIONED]);
    git(folder.path(), &["init", "--quiet"])?;
    assert_eq!(private::faults(folder.path()), [MISSING]);
    put(folder.path(), ".git/info/private", "\n   \n")?;
    assert_eq!(private::faults(folder.path()), [MISSING]);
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
    assert_eq!(PUBLIC, ["LICENSE"]);
    Ok(())
}

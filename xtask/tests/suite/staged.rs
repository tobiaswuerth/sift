use tempfile::tempdir;
use xtask::private::{LISTED, MISSING};
use xtask::staged::{self, PARTIAL};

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
fn a_file_the_check_of_private_words_leaves_out_is_left_out_as_staged_too() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, "LICENSE", "Copyright Hidden Name")?;
    put(root, "crates/model/src/provided.rs", "hidden name/sift-model")?;
    put(root, "crates/model/src/offered.rs", "hidden name/sift-model")?;
    git(root, &["add", "."])?;
    assert_eq!(staged::faults(root), [format!("crates/model/src/offered.rs as staged holds private word 1 {LISTED}")]);
    assert_eq!(xtask::private::faults(root), [format!("crates/model/src/offered.rs holds private word 1 {LISTED}")]);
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

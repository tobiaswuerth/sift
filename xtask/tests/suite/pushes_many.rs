use std::fs;
use std::path::Path;

use xtask::commits::REWRITE;
use xtask::private::LISTED;
use xtask::pushes::{NAMED_AT_ONCE, NO_COMMIT, UNBARRED};

use crate::pushes::{assert_scanned, made, named, pushed, pushed_faults, repository, scanned, tracked};
use crate::{Tested, put};

fn many(root: &Path, count: usize, last: &str) -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let one = |number| {
        let said = if number == count { last } else { "" };
        let made = format!("committer Ada <ada@example.org> {number} +0000\ndata {}\n{said}\n", said.len());
        format!("reset refs/heads/many\ncommit refs/heads/many\nmark :{number}\n{made}")
    };
    put(root, ".git/many", &(1..=count).map(one).collect::<Vec<_>>().concat())?;
    let import = ["fast-import", "--quiet", "--export-marks=.git/marks"];
    let read = fs::File::open(root.join(".git/many"))?;
    assert!(crate::git(root).args(import).stdin(read).status()?.success());
    let marks = fs::read_to_string(root.join(".git/marks"))?;
    let mut numbered: Vec<(usize, String)> = Vec::new();
    for line in marks.lines() {
        let (mark, hash) = line.split_once(' ').ok_or("a mark and a hash")?;
        numbered.push((mark.trim_start_matches(':').parse()?, hash.to_owned()));
    }
    numbered.sort();
    Ok(numbered.into_iter().map(|(_, hash)| hash).collect())
}

fn held_by_the_address(root: &Path, commits: &[String]) -> Tested {
    let names = (0..).zip(commits).map(|(number, hash): (usize, _)| format!("{hash} refs/pull/{number:04}\n"));
    put(root, ".git/origin/packed-refs", &names.collect::<Vec<_>>().concat())?;
    let objects = root.join(".git/objects").to_string_lossy().replace('\\', "/");
    put(root, ".git/origin/objects/info/alternates", &format!("{objects}\n"))?;
    Ok(())
}

fn names(commits: &[String]) -> String {
    let lines = (0..).zip(commits).map(|(number, hash): (usize, _)| pushed(&format!("refs/tags/b{number}"), hash));
    lines.collect::<Vec<_>>().concat()
}

#[test]
fn an_address_that_holds_more_names_than_are_asked_at_once_is_heard_to_its_last() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let mut held = many(root, NAMED_AT_ONCE + 1, "")?;
    held_by_the_address(root, &held)?;
    held.sort();
    let [first, .., last] = held.as_slice() else { return Err("the address holds many".into()) };
    let tree = named(root, &format!("{first}^{{tree}}"))?;
    let merged = made(root).args(["commit-tree", "-p", first, "-p", last, "-m", "both", &tree]).output()?;
    let tip = String::from_utf8(merged.stdout)?.trim().to_owned();
    tracked(root, "origin/both", &tip)?;
    assert_eq!(pushed_faults(root, &pushed("refs/heads/both", &tip), "git"), [format!("refs/heads/both {UNBARRED}")]);
    assert_scanned(root, &[&tip])
}

#[test]
fn many_names_at_commits_the_address_holds_pass_and_nothing_is_read() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let held = many(root, 1000, "")?;
    held_by_the_address(root, &held)?;
    for count in [450, 1000] {
        let lines = names(held.get(..count).unwrap_or_default());
        assert_eq!(lines.lines().count(), count);
        assert_eq!(pushed_faults(root, &lines, "git"), Vec::<String>::new());
        assert_scanned(root, &[])?;
    }
    Ok(())
}

#[test]
fn many_names_at_new_commits_are_all_read_to_the_last() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let fresh = many(root, 600, "by Hidden Name")?;
    let found = pushed_faults(root, &names(&fresh), "git");
    let naming = fresh.last().ok_or("many commits")?;
    let adds = format!("commit {naming} adds private word 1 {LISTED}, in its message: {REWRITE}");
    assert_eq!((found.len(), found.first()), (601, Some(&adds)));
    assert_eq!(found.iter().filter(|fault| fault.ends_with(UNBARRED)).count(), 600);
    let (mut read, mut all) = (scanned(root)?, fresh.clone());
    read.sort();
    all.sort();
    assert_eq!(read, all);
    Ok(())
}

#[test]
fn a_name_that_points_at_no_commit_is_refused_since_no_scan_reads_it() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "docs/page.md", "a hidden-key\n")?;
    held_by_the_address(root, &[crate::pushes::commit(root, "a page")?])?;
    let (tree, page) = (named(root, "HEAD:docs")?, named(root, "HEAD:docs/page.md")?);
    assert!(made(root).args(["tag", "--annotate", "v1", "--message", "a page alone", &page]).status()?.success());
    let tag = named(root, "refs/tags/v1")?;
    for (name, tip) in [("refs/notes/x", &page), ("refs/notes/x", &tree), ("refs/tags/v1", &tag)] {
        assert_eq!(pushed_faults(root, &pushed(name, tip), "git"), [format!("{name} {NO_COMMIT}")]);
    }
    let signed = pushed("refs/tags/https://made-up@example.org", &page);
    assert_eq!(pushed_faults(root, &signed, "git"), [format!("refs/tags/https://example.org {NO_COMMIT}")]);
    Ok(())
}

#[test]
fn a_tag_that_git_does_not_hold_ends_the_reading_of_its_chain_with_its_name() -> Tested {
    let folder = repository()?;
    let absent = "0".repeat(40);
    let read = xtask::tips::chains(folder.path(), &[&absent]).map(|chains| chains.len());
    assert_eq!(
        read.map_err(|error| error.to_string()),
        Err(format!("{absent} missing was not shown by git as an object"))
    );
    Ok(())
}

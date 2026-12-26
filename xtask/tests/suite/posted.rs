use std::fs;
use std::path::{Path, PathBuf};

use tempfile::tempdir;
use xtask::commands::run;
use xtask::posted::{self, Placed};
use xtask::steps::{Check, Gate, Step, Told};

use crate::steps::passed;
use crate::{Heard, Tested, Ticking, failure, heard, pass, put};

const PLACED: &str = if cfg!(windows) { ".git/sift-guard/xtask.exe" } else { ".git/sift-guard/xtask" };
const PROGRAM: &str = if cfg!(windows) { "xtask.exe" } else { "xtask" };
const STEP: Step = Step { name: "guard", check: Check::Told(Told::Guard) };

fn sealed(root: &Path) -> Heard {
    let plan = Gate { full: &[], bar: &[], clock: &Ticking::started() };
    heard(|say| run(&["seal".to_owned()], root, &plan, say))
}

fn landed(root: &Path) -> Tested {
    fs::create_dir(root)?;
    crate::repository(root)?;
    put(root, "xtask/src/guard.rs", "fn judge() {}")?;
    xtask::files::git(root, &["add", "--all"])?;
    let known = ["-c", "user.name=nobody", "-c", "user.email=nobody@example.org"];
    xtask::files::git(root, &[&known[..], &["commit", "--quiet", "--message", "one"]].concat())?;
    Ok(())
}

fn lane(root: &Path, at: &Path) -> Tested {
    let place = at.to_string_lossy().into_owned();
    xtask::files::git(root, &["worktree", "add", "--quiet", "--detach", &place])?;
    Ok(())
}

fn real(path: &Path) -> std::io::Result<PathBuf> {
    fs::canonicalize(path)
}

#[test]
fn the_guard_is_named_until_it_is_placed_and_whenever_it_or_its_sources_change() -> Tested {
    let folder = tempdir()?;
    let root = folder.path().join("main");
    landed(&root)?;
    put(&root, "target/built", "a guard")?;
    let built = root.join("target/built");
    let checkout = xtask::files::git_folder(&root)?.parent().map_or_default(Path::to_path_buf);
    let program = xtask::files::git_folder(&root)?.join("sift-guard").join(PROGRAM);
    let fault = format!(
        "the guard {} is missing, was changed, or was built from other sources than {1} holds, so sub-agents are not \
         held to the rules as they stand: run `cargo xtask seal` in {1}",
        program.display(),
        checkout.display()
    );
    let named = crate::fail(&[fault.as_str()]);
    assert_eq!(passed(&STEP, &root), named);
    posted::place(&root, &built)?;
    assert_eq!(passed(&STEP, &root), pass(&[]));
    put(&root, "xtask/src/shell.rs", "fn read() {}")?;
    assert_eq!(passed(&STEP, &root), named);
    posted::place(&root, &built)?;
    assert_eq!(passed(&STEP, &root), pass(&[]));
    fs::write(&program, b"cut short")?;
    assert_eq!(passed(&STEP, &root), named);
    fs::remove_file(&program)?;
    assert_eq!(passed(&STEP, &root), named);
    Ok(())
}

#[test]
fn a_seal_in_a_worktree_leaves_the_guard_of_the_main_checkout_alone_and_says_where_to_place_it() -> Tested {
    let folder = tempdir()?;
    let (root, other) = (folder.path().join("main"), folder.path().join("lane"));
    landed(&root)?;
    lane(&root, &other)?;
    let checkout = xtask::files::git_folder(&root)?.parent().map_or_default(Path::to_path_buf);
    let said = format!(
        "sealed; the guard is placed from the main checkout alone: once this change has landed there, run \
         `cargo xtask seal` in {}",
        checkout.display()
    );
    assert_eq!(sealed(&other), pass(&[said.as_str()]));
    assert!(other.join("proof/seal").is_file());
    assert!(!root.join(".git/sift-guard").exists());
    let placed = posted::place(&other, &std::env::current_exe()?)?;
    assert!(matches!(placed, Placed::Elsewhere(main) if real(&main)? == real(&root)?));
    Ok(())
}

#[test]
fn a_tree_that_changes_the_gate_itself_is_not_held_to_the_guard_and_one_that_does_not_is() -> Tested {
    let folder = tempdir()?;
    let (root, other) = (folder.path().join("main"), folder.path().join("lane"));
    landed(&root)?;
    lane(&root, &other)?;
    assert!(!passed(&STEP, &other).green);
    put(&other, "xtask/src/guard.rs", "fn judge() { again() }")?;
    assert_eq!(passed(&STEP, &other), pass(&[]));
    fs::remove_dir_all(root.join("xtask"))?;
    assert_eq!(passed(&STEP, &other), pass(&[]));
    let nowhere = folder.path().join("nowhere");
    let unjudged = passed(&STEP, &nowhere);
    assert!(!unjudged.green);
    let begun = "the guard of the sub-agents cannot be judged: ";
    assert!(unjudged.said.first().is_some_and(|said| said.starts_with(begun)), "{unjudged:?}");
    Ok(())
}

#[test]
fn a_guard_is_replaced_whole_under_its_one_name_and_nothing_is_left_beside_it() -> Tested {
    let folder = tempdir()?;
    let root = folder.path().join("main");
    landed(&root)?;
    for text in ["the first guard", "the second", "the second"] {
        put(&root, "target/built", text)?;
        let placed = posted::place(&root, &root.join("target/built"))?;
        assert!(matches!(placed, Placed::Here(guard) if guard.ends_with(PROGRAM)));
        assert_eq!(fs::read_to_string(root.join(PLACED))?, text);
        assert_eq!(passed(&STEP, &root), pass(&[]));
    }
    let mut held: Vec<_> = fs::read_dir(root.join(".git/sift-guard"))?.collect::<Result<Vec<_>, _>>()?;
    held.sort_by_key(fs::DirEntry::file_name);
    let names: Vec<String> = held.iter().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(names, ["placed", PROGRAM]);
    Ok(())
}

#[cfg(windows)]
#[test]
fn a_guard_that_is_in_use_stays_whole_with_its_record_and_the_new_one_waits() -> Tested {
    let folder = tempdir()?;
    let root = folder.path().join("main");
    landed(&root)?;
    put(&root, "target/built", "the first guard")?;
    posted::place(&root, &root.join("target/built"))?;
    let used = crate::unreadable(&root.join(PLACED))?;
    put(&root, "target/built", "the second")?;
    let why = failure(fs::File::options().append(true).open(root.join(PLACED)));
    assert_eq!((failure(posted::place(&root, &root.join("target/built"))), used.held()), (why, true));
    drop(used);
    assert_eq!(fs::read_to_string(root.join(PLACED))?, "the first guard");
    assert!(!root.join(".git/sift-guard/xtask.writing").exists());
    assert_eq!(passed(&STEP, &root), pass(&[]));
    Ok(())
}

#[test]
fn a_guard_that_cannot_be_placed_is_told_apart_from_a_seal_that_cannot_be_written() -> Tested {
    let folder = tempdir()?;
    let root = folder.path().join("main");
    landed(&root)?;
    fs::create_dir_all(root.join(PLACED))?;
    let told = sealed(&root);
    let why = failure(fs::File::options().append(true).open(root.join(PLACED)));
    let said = format!(
        "the seal is written, but the guard could not be placed, so the one before it still stands: {why}: run \
         `cargo xtask seal` again"
    );
    assert_eq!(told, crate::fail(&[said.as_str()]));
    assert!(root.join("proof/seal").is_file());
    let left: Vec<_> = fs::read_dir(root.join(".git/sift-guard"))?.collect::<Result<Vec<_>, _>>()?;
    assert_eq!(left.len(), 1);
    Ok(())
}

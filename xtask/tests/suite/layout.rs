use std::collections::BTreeMap;

use tempfile::tempdir;
use xtask::files::git;
use xtask::layout::{
    ILLEGIBLE, INDIRECT, STRAY, TOP, UNHOUSED, UNKEPT, UNLINKED, faults, staged_faults, strays, unhoused, unkept,
    unlinked,
};
use xtask::steps::{BAR, Check, STEPS, Step, Told};

use crate::{Tested, fail, failure, heard, put, repository};

fn paths(listed: &[&str]) -> Vec<String> {
    listed.iter().map(|path| (*path).to_owned()).collect()
}

fn stage(root: &std::path::Path, paths: &[&str]) -> std::io::Result<()> {
    let status = crate::git(root).arg("add").args(paths).status()?;
    if status.success() { Ok(()) } else { Err(std::io::Error::other("git add failed")) }
}

fn texts(held: &[(&str, &str)]) -> BTreeMap<String, String> {
    held.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())).collect()
}

#[test]
fn a_new_top_folder_or_file_is_named_once_and_the_listed_ones_pass() {
    let tree = paths(&["Cargo.toml", "crates/one/src/lib.rs", "notes/first.txt", "notes/second.txt", "scratch.md"]);
    let wanted = [format!("notes {STRAY}"), format!("scratch.md {STRAY}")];
    assert_eq!(strays(&tree, TOP), wanted);
    assert_eq!(strays(&paths(&["Cargo.toml", "docs/README.md", "xtask/src/lib.rs"]), TOP), Vec::<String>::new());
}

#[test]
fn a_crates_folder_holds_its_manifest_its_sources_and_its_tests_and_nothing_else() {
    let own = ["crates/one/Cargo.toml", "crates/one/src/lib.rs", "crates/one/tests/suite/main.rs", "xtask/src/lib.rs"];
    let elsewhere = ["docs/README.md", "hooks/pre-commit", "crates.md"];
    assert_eq!(unhoused(&paths(&[own.as_slice(), &elsewhere].concat())), Vec::<String>::new());
    let tree = paths(&[
        "crates/one/~/sift/sift.toml",
        "crates/one/~/sift/LOCK",
        "crates/one/cpu/sift.toml",
        "crates/one/src/lib.rs",
        "crates/src",
        "xtask/notes.txt",
    ]);
    let wanted = ["crates/one/cpu", "crates/one/~", "crates/src", "xtask/notes.txt"];
    assert_eq!(unhoused(&tree), wanted.map(|entry| format!("{entry} {UNHOUSED}")));
}

#[test]
fn the_hooks_the_audits_and_the_proof_hold_the_gates_files_and_the_records_of_the_crates_alone() {
    let own = paths(&[
        "crates/one/Cargo.toml",
        "hooks/commit-msg",
        "hooks/pre-commit",
        "proof/api/one.txt",
        "proof/attacks.txt",
        "proof/expectations/one.txt",
        "proof/ledger/one.txt",
        "proof/ledger/xtask.txt",
        "proof/seal",
        "supply-chain/audits.toml",
        "supply-chain/config.toml",
        "supply-chain/imports.lock",
        "xtask/Cargo.toml",
        "docs/anything.txt",
        "proofs.md",
    ]);
    assert_eq!(unkept(&own), Vec::<String>::new());
    let foreign = [
        "hooks/pre-commit.sample",
        "proof/api/deep/one.txt",
        "proof/api/one",
        "proof/ledger/gone.txt",
        "proof/old.txt",
        "supply-chain/notes.md",
    ];
    let tree = [own, paths(&foreign)].concat();
    assert_eq!(unkept(&tree), foreign.map(|path| format!("{path} {UNKEPT}")));
}

#[test]
fn a_symbolic_link_and_a_repository_within_the_repository_are_named_from_the_index() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    put(root, "crates/one/src/lib.rs", "")?;
    put(root, "hooks/pre-commit", "a hook that may run")?;
    stage(root, &["crates/one/src/lib.rs"])?;
    let held = git(root, &["hash-object", "-w", "hooks/pre-commit"])?;
    let entered =
        [["100755", "hooks/pre-commit"], ["120000", "crates/one/src/a link.rs"], ["160000", "crates/one/src/within"]];
    for [mode, path] in entered {
        git(root, &["update-index", "--add", "--cacheinfo", &format!("{mode},{},{path}", held.trim())])?;
    }
    let named = ["crates/one/src/a link.rs", "crates/one/src/within"].map(|path| format!("{path} {INDIRECT}"));
    assert_eq!(staged_faults(root), named);
    assert_eq!(faults(root), named);
    Ok(())
}

#[test]
fn a_file_in_docs_must_be_linked_from_an_entrance_or_from_a_linked_document() {
    let tree = paths(&[
        "README.md",
        "docs/README.md",
        "docs/first.md",
        "docs/deep/second.md",
        "docs/picture.png",
        "docs/note.md",
        "docs/deep/lost.txt",
        "crates/one/README.md",
    ]);
    let held = texts(&[
        ("README.md", "See [the concept](docs/README.md) and [the web](https://example.org/docs/note.md)."),
        ("docs/README.md", "Read [first](first.md#part \"a title\") and [mail](mailto:someone@example.org)."),
        ("docs/first.md", "Then [second](./deep/second.md) and [back](README.md) and [nothing]()."),
        ("docs/deep/second.md", "A ![picture](../picture.png) and [up](../../README.md)."),
        ("docs/note.md", "Links [first](first.md), yet nothing links here."),
    ]);
    let wanted = [format!("docs/note.md {UNLINKED}"), format!("docs/deep/lost.txt {UNLINKED}")];
    assert_eq!(unlinked(&tree, &held), wanted);
}

#[test]
fn a_link_inside_code_is_no_link() {
    let tree = paths(&["docs/README.md", "docs/fenced.md", "docs/inline.md", "docs/tilde.md", "docs/after.md"]);
    let text = "Write `[so](inline.md)`.\n\n```text\n[so](fenced.md)\n~~~\n[so](fenced.md)\n```\n\n  ~~~\n[so](tilde.md)\n```\n~~~\n\nRead [`after`](after.md).\n";
    let wanted = ["fenced", "inline", "tilde"].map(|name| format!("docs/{name}.md {UNLINKED}"));
    assert_eq!(unlinked(&tree, &texts(&[("docs/README.md", text)])), wanted);
}

#[test]
fn the_agents_file_is_an_entrance_too_and_a_tree_without_docs_has_nothing_unlinked() {
    let tree = paths(&["AGENTS.md", "docs/store.md"]);
    assert_eq!(unlinked(&tree, &texts(&[("AGENTS.md", "[the store](docs/store.md)")])), Vec::<String>::new());
    assert_eq!(unlinked(&paths(&["Cargo.toml"]), &BTreeMap::new()), Vec::<String>::new());
}

#[test]
fn the_bar_reads_what_is_staged_and_the_gate_the_tree() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let unlisted = failure(git(root, &["ls-files", "-z", "--cached"]));
    let outside = format!("git cannot list the files of the repository: {unlisted}");
    assert_eq!(staged_faults(root), std::slice::from_ref(&outside));
    let step = Step { name: "layout", check: Check::Told(Told::StagedLayout) };
    assert_eq!(heard(|say| step.passed(root, say)), fail(&[outside.as_str()]));
    repository(root)?;
    put(root, "README.md", "[the concept](docs/README.md)\n")?;
    put(root, "docs/README.md", "The concept.\n")?;
    put(root, "docs/unstaged.md", "Not staged.\n")?;
    put(root, "scratch/unstaged.txt", "Not staged.\n")?;
    put(root, "crates/one/~/sift.toml", "Not staged.\n")?;
    put(root, ".gitignore", "ignored/\n")?;
    put(root, "ignored/built.txt", "Ignored, so no part of the tree.\n")?;
    stage(root, &["README.md", "docs/README.md", ".gitignore"])?;
    assert_eq!(staged_faults(root), Vec::<String>::new());
    let whole =
        [format!("scratch {STRAY}"), format!("crates/one/~ {UNHOUSED}"), format!("docs/unstaged.md {UNLINKED}")];
    assert_eq!(faults(root), whole);
    let tree = Step { name: "layout", check: Check::Told(Told::Layout) };
    assert_eq!(heard(|say| tree.passed(root, say)).said, whole);
    stage(root, &["docs/unstaged.md", "scratch/unstaged.txt", "crates/one"])?;
    assert_eq!(staged_faults(root), whole);
    Ok(())
}

#[test]
fn the_bar_follows_the_links_as_they_are_staged_and_the_gate_as_they_are_written() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    put(root, "docs/README.md", "The concept.\n")?;
    put(root, "docs/new.md", "A new document.\n")?;
    stage(root, &["docs/README.md", "docs/new.md"])?;
    put(root, "docs/README.md", "Read [the new one](new.md).\n")?;
    let lost = [format!("docs/new.md {UNLINKED}")];
    assert_eq!(staged_faults(root), lost);
    assert_eq!(faults(root), Vec::<String>::new());
    stage(root, &["docs/README.md"])?;
    put(root, "docs/README.md", "The concept.\n")?;
    assert_eq!(staged_faults(root), Vec::<String>::new());
    assert_eq!(faults(root), lost);
    Ok(())
}

#[test]
fn a_document_that_cannot_be_read_is_named_and_says_nothing_of_the_others() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    put(root, "docs/first.md", "The first.\n")?;
    let concept = root.join("docs/README.md");
    let wide = "[first](first.md)\n".encode_utf16().flat_map(u16::to_le_bytes);
    std::fs::write(&concept, [0xff, 0xfe].into_iter().chain(wide).collect::<Vec<u8>>())?;
    stage(root, &["docs"])?;
    let illegible = [format!("docs/README.md {ILLEGIBLE}")];
    assert_eq!(faults(root), illegible);
    assert_eq!(staged_faults(root), illegible);
    put(root, "docs/README.md", "[first](first.md)\n")?;
    assert_eq!(faults(root), Vec::<String>::new());
    let lock = crate::unreadable(&concept)?;
    let why = failure(std::fs::read(&concept));
    assert_eq!(faults(root), [format!("docs/README.md cannot be read, so its links are unknown: {why}")]);
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_file_that_is_deleted_and_not_yet_staged_is_no_part_of_the_tree() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    repository(root)?;
    put(root, "docs/README.md", "[old](old.md)\n")?;
    put(root, "docs/old.md", "An old document.\n")?;
    put(root, "scratch.txt", "")?;
    stage(root, &["docs", "scratch.txt"])?;
    put(root, "docs/README.md", "The concept.\n")?;
    std::fs::remove_file(root.join("docs/old.md"))?;
    std::fs::remove_file(root.join("scratch.txt"))?;
    assert_eq!(faults(root), Vec::<String>::new());
    assert_eq!(staged_faults(root), [format!("scratch.txt {STRAY}")]);
    Ok(())
}

#[test]
fn the_gate_checks_the_layout_of_the_tree_and_the_bar_that_of_what_is_staged() {
    let told = |steps: &[Step], name: &str| {
        steps.iter().find(|step| step.name == name).map(|step| match &step.check {
            Check::Told(Told::Layout) => "tree",
            Check::Told(Told::StagedLayout) => "staged",
            Check::Told(_)
            | Check::Command(_)
            | Check::Unused(_)
            | Check::Dependencies(_)
            | Check::Vetted(_)
            | Check::Advisories(_)
            | Check::Build(_)
            | Check::Tests(_)
            | Check::Linux(_)
            | Check::Mutants(_)
            | Check::Attack(_)
            | Check::Package(_) => "other",
        })
    };
    assert_eq!(told(STEPS, "layout"), Some("tree"));
    assert_eq!(told(BAR, "staged-layout"), Some("staged"));
    assert_eq!(told(BAR, "layout"), None);
    assert_eq!(told(STEPS, "staged-layout"), None);
}

#[test]
fn a_link_behind_code_that_runs_over_a_line_end_is_a_link_still() {
    let tree = paths(&["docs/README.md", "docs/store.md", "docs/inside.md", "docs/later.md"]);
    let text = "Run `cargo xtask\nbar` and read [the store](store.md), not `[this](inside.md)\nat all`.\n\nA span left open `here\n\n[later](later.md)\n";
    let wanted = [format!("docs/inside.md {UNLINKED}")];
    assert_eq!(unlinked(&tree, &texts(&[("docs/README.md", text)])), wanted);
}

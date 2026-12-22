use tempfile::tempdir;
use xtask::docnames::{self, UNNAMED, UNREAD_DOCUMENT};

use crate::{Tested, failure, put, source, unreadable};

#[test]
fn a_name_in_backticks_must_exist_in_the_code_or_the_repository() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, "crates/one/src/lib.rs", "")?;
    put(root, "Cargo.toml", "")?;
    put(root, "README.md", "Run `sift add notes` and read `Straße`, `JSON`, `size`.")?;
    let doc = [
        "`Held` and `Held.name` and `Kind::Low` and `MOST` and `Act` and `Alias` and `SHARED` and `Pair`",
        "`sift_store::publish::publish` and `crate::deep::down` and `std::env` and `sift_core::Missing`",
        "`crates/one/src/lib.rs` and `crates/one/src/lib.rs:12` and `crates/<name>/` and `crates/*/tests`",
        "`crates/gone.rs` and `Cargo.toml` and `Missing` and `docs/` and `sift_x::{a, b}`",
        "`crates/One/src/lib.rs` and `crates/one/./src/lib.rs` and `docs/Page.md`",
        "`Kind` and `sift_core::Low` and `sift_core::name` and `sift_core::LIMIT` and `sift_core::MOST` and `sift_core::SHARED` and `sift_core::new` and `sift_core::act`",
    ];
    put(root, "docs/page.md", &doc.join("\n"))?;
    put(root, "docs/notes.txt", "`Missing` is not read here")?;
    let code = "pub struct Held { name: String }\nstruct Pair(u8);\ntype Alias = u8;\nstatic SHARED: u8 = 1;\nenum Kind { Low }\nconst MOST: u8 = 1;\ntrait Act { fn act(&self); }\nmod deep { pub fn down() {} }\nfn publish() {}\nimpl Held { const LIMIT: u8 = 1; fn new() {} }";
    let sources = [source("crates/one/src/a.rs", code)];
    let trees = xtask::syntax::parse(&sources);
    let unnamed = |line: usize, name: &str| format!("docs/page.md:{line}: `{name}` {UNNAMED}");
    let expected = [
        unnamed(2, "sift_core::Missing"),
        unnamed(4, "crates/gone.rs"),
        unnamed(4, "Missing"),
        unnamed(5, "crates/One/src/lib.rs"),
        unnamed(5, "docs/Page.md"),
    ];
    assert_eq!(docnames::faults(root, &trees.parsed), expected);
    Ok(())
}

#[test]
fn a_place_the_repository_leaves_out_is_named_by_its_ignore_file_and_not_by_what_lies_on_disk() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    put(root, ".gitignore", "# built\n/target\n\n/.claude/worktrees/\n!/.claude/kept\n*.log\n")?;
    put(root, ".claude/settings.json", "{}")?;
    let doc = [
        "`.claude/worktrees/` and `.claude/worktrees/one/notes.md:3` and `.claude/settings.json` and `.claude/`",
        "`.claude/worktree/` and `.claude/worktrees-old/` and `.claude/kept` and `.claude/built.log`",
    ];
    put(root, "AGENTS.md", &doc.join("\n"))?;
    let trees = xtask::syntax::parse(&[]);
    let unnamed = |name: &str| format!("AGENTS.md:2: `{name}` {UNNAMED}");
    let expected = [
        unnamed(".claude/worktree/"),
        unnamed(".claude/worktrees-old/"),
        unnamed(".claude/kept"),
        unnamed(".claude/built.log"),
    ];
    assert_eq!(docnames::faults(root, &trees.parsed), expected);
    std::fs::remove_file(root.join(".gitignore"))?;
    let unlisted = format!("AGENTS.md:1: `.claude/worktrees/` {UNNAMED}");
    assert_eq!(docnames::faults(root, &trees.parsed).first(), Some(&unlisted));
    Ok(())
}

#[test]
fn a_repository_without_docs_checks_its_root_documents_only() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "AGENTS.md", "`Absent`")?;
    let sources = [source("crates/one/src/a.rs", "fn present() {}")];
    let trees = xtask::syntax::parse(&sources);
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), [format!("AGENTS.md:1: `Absent` {UNNAMED}")]);
    Ok(())
}

#[test]
fn a_root_file_or_document_in_backticks_is_a_path_that_must_exist() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "deny.toml", "")?;
    put(folder.path(), "AGENTS.md", "`deny.toml`, `AGENTS.md`, `rustfmt.toml` and `README.md`")?;
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(
        docnames::faults(folder.path(), &trees.parsed),
        [format!("AGENTS.md:1: `rustfmt.toml` {UNNAMED}"), format!("AGENTS.md:1: `README.md` {UNNAMED}")]
    );
    Ok(())
}

#[test]
fn a_document_that_cannot_be_read_is_named_and_a_missing_one_is_not() -> Tested {
    let folder = tempdir()?;
    let path = folder.path().join("AGENTS.md");
    put(folder.path(), "AGENTS.md", "`Absent`")?;
    let trees = xtask::syntax::parse(&[]);
    let locked = unreadable(&path)?;
    let why = failure(std::fs::read_to_string(&path));
    let found = docnames::faults(folder.path(), &trees.parsed);
    drop(locked);
    assert_eq!(found, [format!("AGENTS.md: {why}: {UNREAD_DOCUMENT}")]);
    Ok(())
}

#[test]
fn a_docs_folder_that_cannot_be_listed_is_named() -> Tested {
    let folder = tempdir()?;
    put(folder.path(), "docs", "a file where the folder should be")?;
    let why = failure(std::fs::read_dir(folder.path().join("docs")));
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), [format!("docs: {why}: {UNREAD_DOCUMENT}")]);
    Ok(())
}

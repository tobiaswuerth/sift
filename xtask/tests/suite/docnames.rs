use tempfile::tempdir;
use xtask::docnames::{self, UNNAMED, UNREAD_DOCUMENT};

use crate::{Tested, failure, put, source, unreadable};

#[test]
fn a_name_in_backticks_must_exist_in_the_code_or_the_repository() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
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
    crate::repository(root)?;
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
fn every_spelling_of_a_name_is_judged_and_a_foreign_word_without_one_is_not() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "supply-chain/config.toml", "[policy]\nkept_in_settings = true\n")?;
    let known = "`publish_rows` `MOST_ROWS` `begin()` `Engine::close` `std::env::gone` `kept_in_settings` `plain` `JSON` \
                 `supply-chain/config.toml` `a.b` `()` `sift_x::{a, b}`";
    let lacking = "`publish_row` `MOST_ROW` `began()` `Engine::clse` `Motor::close` `supply-chain/gone.toml` `plain()`";
    put(root, "docs/page.md", &format!("{known}\n{lacking}\n"))?;
    let code =
        "const MOST_ROWS: u8 = 1; struct Engine; impl Engine { fn close() {} } fn publish_rows() {} fn begin() {}";
    let sources = [source("crates/one/src/a.rs", code)];
    let trees = xtask::syntax::parse(&sources);
    let names =
        ["publish_row", "MOST_ROW", "began()", "Engine::clse", "Motor::close", "supply-chain/gone.toml", "plain()"];
    let expected = names.map(|name| format!("docs/page.md:2: `{name}` {UNNAMED}"));
    assert_eq!(docnames::faults(root, &trees.parsed), expected);
    Ok(())
}

#[test]
fn a_span_of_several_words_or_lines_is_read_whole_and_each_name_in_it_is_judged() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let page = [
        "Run `sift add notes --from docs/gone.md` or (`let kept = (docs/lost.md, Absent);`) and `one gone_there",
        "ends` before `Absent`.",
        "",
        "A lone ` is no span: Absent,",
        "",
        "`Absent`, of which",
        "```text",
        "`Absent` is shown, not named",
        "```",
        "no more.",
    ];
    put(root, "docs/page.md", &page.join("\n"))?;
    let trees = xtask::syntax::parse(&[]);
    let unnamed = |line: usize, name: &str| format!("docs/page.md:{line}: `{name}` {UNNAMED}");
    let expected = [
        unnamed(1, "docs/gone.md"),
        unnamed(1, "docs/lost.md"),
        unnamed(1, "gone_there"),
        unnamed(2, "Absent"),
        unnamed(6, "Absent"),
    ];
    assert_eq!(docnames::faults(root, &trees.parsed), expected);
    Ok(())
}

#[test]
fn a_document_may_not_name_what_only_this_disk_holds() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".gitignore", "*.log\n")?;
    put(root, "crates/one/src/lib.rs", "")?;
    put(root, "crates/one/built.log", "left out by git")?;
    std::fs::create_dir_all(root.join("crates/empty"))?;
    let doc = "`crates/one/built.log`, `crates/empty/`, `crates/on`, `crates/one/src/lib.rs/` and `crates/one/`";
    put(root, "docs/deep/page.md", doc)?;
    put(root, "docs/built.log.md", "`Missing`")?;
    put(root, "docs/kept.log", "`Missing`")?;
    put(root, "crates/one/notes.md", "`Missing` is not read here")?;
    let trees = xtask::syntax::parse(&[]);
    let unnamed = |document: &str, name: &str| format!("{document}:1: `{name}` {UNNAMED}");
    let expected = [
        unnamed("docs/built.log.md", "Missing"),
        unnamed("docs/deep/page.md", "crates/one/built.log"),
        unnamed("docs/deep/page.md", "crates/empty/"),
        unnamed("docs/deep/page.md", "crates/on"),
    ];
    assert_eq!(docnames::faults(root, &trees.parsed), expected);
    Ok(())
}

#[test]
fn a_place_the_ignore_file_names_is_left_out_only_while_the_repository_holds_nothing_there() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/src/lib.rs", "")?;
    put(root, "AGENTS.md", "`crates/gone.rs` and `proof/gone.txt`")?;
    xtask::files::git(root, &["add", "--all"])?;
    put(root, ".gitignore", "/crates/\n/proof/\n")?;
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(root, &trees.parsed), [format!("AGENTS.md:1: `crates/gone.rs` {UNNAMED}")]);
    Ok(())
}

#[test]
fn a_file_that_git_still_tracks_and_the_tree_lacks_is_no_file_to_name() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "crates/one/src/lib.rs", "")?;
    put(root, "AGENTS.md", "`crates/one/src/lib.rs`")?;
    xtask::files::git(root, &["add", "--all"])?;
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(root, &trees.parsed), Vec::<String>::new());
    std::fs::remove_file(root.join("crates/one/src/lib.rs"))?;
    assert_eq!(docnames::faults(root, &trees.parsed), [format!("AGENTS.md:1: `crates/one/src/lib.rs` {UNNAMED}")]);
    Ok(())
}

#[test]
fn a_repository_without_docs_checks_its_root_documents_only() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "AGENTS.md", "`Absent`")?;
    let sources = [source("crates/one/src/a.rs", "fn present() {}")];
    let trees = xtask::syntax::parse(&sources);
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), [format!("AGENTS.md:1: `Absent` {UNNAMED}")]);
    Ok(())
}

#[test]
fn a_root_file_or_document_in_backticks_is_a_path_that_must_exist() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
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
    crate::repository(folder.path())?;
    put(folder.path(), "AGENTS.md", "`Absent`")?;
    let trees = xtask::syntax::parse(&[]);
    let locked = unreadable(&path)?;
    let why = failure(std::fs::read_to_string(&path));
    let found = docnames::faults(folder.path(), &trees.parsed);
    drop(locked);
    assert_eq!(found, [format!("AGENTS.md: {why}: {UNREAD_DOCUMENT}")]);
    std::fs::remove_file(&path)?;
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), Vec::<String>::new());
    Ok(())
}

#[test]
fn documents_that_git_cannot_list_are_named() -> Tested {
    let folder = tempdir()?;
    let why = failure(xtask::files::present(folder.path()));
    assert!(why.starts_with("git ls-files "), "{why}");
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), [format!("docs: {why}: {UNREAD_DOCUMENT}")]);
    Ok(())
}

#[test]
fn a_source_file_named_without_its_folder_must_lie_somewhere() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "crates/one/src/session.rs", "")?;
    put(folder.path(), "AGENTS.md", "`session.rs` holds the seam, `nosuch.rs` nothing, and `*.rs` is a pattern")?;
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), [format!("AGENTS.md:1: `nosuch.rs` {UNNAMED}")]);
    Ok(())
}

#[test]
fn a_file_is_known_by_its_last_name_only_where_it_is_a_source_file() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "docs/README.md", "")?;
    put(root, "crates/one/Cargo.toml", "")?;
    put(root, "crates/one/src/session.rs", "")?;
    let said =
        "`README.md`, `Cargo.toml`, `session.rs`, `session.rs:12`, `nosuch.rs`, `nosuch.rs:12` and the ending `.rs`";
    put(root, "AGENTS.md", said)?;
    let trees = xtask::syntax::parse(&[]);
    let unnamed = ["README.md", "Cargo.toml", "nosuch.rs", "nosuch.rs:12"];
    assert_eq!(docnames::faults(root, &trees.parsed), unnamed.map(|name| format!("AGENTS.md:1: `{name}` {UNNAMED}")));
    Ok(())
}

#[test]
fn a_block_fenced_with_tildes_is_no_prose_and_a_page_is_one_whatever_the_case_of_its_ending() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, "docs/README.md", "~~~\n`Absent` in a block\n~~~\n\n```\n`Absent` too\n```\n\n[a page](page.MD)\n")?;
    put(root, "docs/page.MD", "`Absent` in prose\n")?;
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(root, &trees.parsed), [format!("docs/page.MD:1: `Absent` {UNNAMED}")]);
    Ok(())
}

#[test]
fn what_follows_a_fenced_block_is_prose_again() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "AGENTS.md", "```\n`Skipped` in a block\n```\n\n`Absent` in prose\n")?;
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), [format!("AGENTS.md:5: `Absent` {UNNAMED}")]);
    Ok(())
}

#[test]
fn prose_after_a_closed_fence_is_read_again() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "AGENTS.md", "```\n`Hidden`\n```\n\n`Absent`\n")?;
    let trees = xtask::syntax::parse(&[]);
    assert_eq!(docnames::faults(folder.path(), &trees.parsed), [format!("AGENTS.md:5: `Absent` {UNNAMED}")]);
    Ok(())
}

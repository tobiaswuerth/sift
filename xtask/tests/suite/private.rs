use std::path::Path;

use tempfile::tempdir;
use xtask::machines::TRACED;
use xtask::private::{
    self, LISTED, MACHINE_NAMED, MISSING, PUBLIC, SCANNER, SECRET, Spared, UNVERSIONED, message_leaks, open,
};

use crate::{Tested, put};

fn git(root: &Path, arguments: &[&str]) -> Tested {
    let status = crate::git(root).args(arguments).status()?;
    assert!(status.success());
    Ok(())
}

pub(crate) fn unscanned() -> Option<String> {
    let started = xtask::children::program(SCANNER).arg("version").output();
    started.err().map(|error| xtask::waits::fault(SCANNER, &error))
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

const GARBLED: &str = "the git folder's info/private holds a control character, as a file does that a power cut spoiled: \
                       write its words anew, one per line";

#[test]
fn a_list_saved_with_a_byte_order_mark_keeps_its_first_word_and_its_other_letters() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    git(root, &["init", "--quiet"])?;
    put(root, ".git/info/private", "\u{feff}Hidden Name\r\n\tJ\u{fc}rgen Example\t\r\n\r\n")?;
    assert_eq!(private::listed_words(root).map_err(|error| error.to_string())?, ["hidden name", "j\u{fc}rgen example"]);
    put(root, "docs/page.md", "Written by hidden name.")?;
    assert_eq!(private::faults(root), [format!("docs/page.md holds private word 1 {LISTED}")]);
    put(root, ".git/info/private", "\u{feff}\n")?;
    assert_eq!(private::faults(root), [MISSING]);
    Ok(())
}

#[test]
fn a_list_that_holds_a_control_character_is_no_list_and_every_check_says_so() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let zeros = [1, 2, 25, 4096].map(|length| "\0".repeat(length));
    let others = ["hidden name\n\0\0\0", "h\0i\0d\0", "hidden\u{1b}name\n", "\u{feff}\0"].map(str::to_owned);
    for text in zeros.iter().chain(&others) {
        put(root, ".git/info/private", text)?;
        assert_eq!(private::faults(root), [GARBLED], "{text:?}");
        assert_eq!(private::message_faults(root, "A plain message"), [GARBLED], "{text:?}");
        assert_eq!(xtask::staged::faults(root), [GARBLED], "{text:?}");
    }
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
        format!("LICENSE holds private word 1 {LISTED}"),
        format!("crates/one/src/lib.rs holds private word 2 {LISTED}"),
        format!("docs/page.md holds private word 1 {LISTED}"),
    ];
    let mut faults = private::faults(root);
    faults.sort();
    assert_eq!(faults, expected);
    let file = root.join("docs/page.md");
    let lock = crate::unreadable(&file)?;
    let why = crate::failure(std::fs::read(&file));
    let mut locked = private::faults(root);
    locked.sort();
    assert_eq!(
        locked,
        [
            format!("LICENSE holds private word 1 {LISTED}"),
            format!("crates/one/src/lib.rs holds private word 2 {LISTED}"),
            format!("docs/page.md cannot be read: {why}"),
        ]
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
fn a_public_file_may_hold_the_one_word_it_names_by_its_hash_and_no_other_file_may() {
    let words = ["hidden name", "harbor-account"].map(str::to_owned);
    let public =
        [Spared { file: "LICENSE", word: "3b97f48fc21540a1659dc30a4a26464e" }, Spared { file: "one.rs", word: "0000" }];
    assert_eq!(xtask::seal::hashed(b"hidden name"), "3b97f48fc21540a1659dc30a4a26464e");
    assert_eq!(open(&public, "LICENSE", &words), [1]);
    assert_eq!(open(&public, "one.rs", &words), [0_usize; 0]);
    assert_eq!(open(&public, "docs/page.md", &words), [0_usize; 0]);
}

#[test]
fn two_files_are_public_and_each_names_one_word() {
    let files: Vec<&str> = PUBLIC.iter().map(|entry| entry.file).collect();
    assert_eq!(files, ["LICENSE", "crates/model/src/provided.rs"]);
    assert!(PUBLIC.iter().all(|entry| entry.word.len() == xtask::seal::HASH_LETTERS));
    assert!(files.iter().all(|file| crate::real_root().join(file).is_file()));
}

#[test]
fn a_private_word_is_found_in_a_file_of_wide_letters_in_the_tree_and_as_staged() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    let little: Vec<u8> = "\u{feff}by Hidden Name".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let big: Vec<u8> = "\u{feff}by Hidden Name".encode_utf16().flat_map(u16::to_be_bytes).collect();
    std::fs::write(root.join("little.txt"), little)?;
    std::fs::write(root.join("big.txt"), big)?;
    let named = |how: &str| ["big.txt", "little.txt"].map(|path| format!("{path}{how} holds private word 1 {LISTED}"));
    assert_eq!(private::faults(root), named(""));
    git(root, &["add", "little.txt", "big.txt"])?;
    assert_eq!(xtask::staged::faults(root), named(" as staged"));
    Ok(())
}

#[test]
fn a_commit_message_that_names_a_folder_of_a_machine_is_refused_by_its_line() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), ".git/info/private", "hidden name\n")?;
    let message = "A title by Hidden Name\n\nD:/work/one\n/home/ada/two\n";
    let expected = [
        format!("the commit message holds private word 1 {LISTED}"),
        format!("line 3 of the commit message {MACHINE_NAMED}"),
        format!("line 4 of the commit message {MACHINE_NAMED}"),
    ];
    assert_eq!(private::message_faults(folder.path(), message), expected);
    Ok(())
}

#[test]
fn a_commit_message_that_holds_a_secret_is_refused_even_with_the_marker_that_silences_the_scanner() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    let secret = ["ghp", "_", "u8jzPde0IgxLd6GncfBAepfJBd0Kh8oOOL8d"].concat();
    let silenced = [secret.as_str(), " # gitleaks", ":allow"].concat();
    for (text, refused) in [("A plain title\n", false), (secret.as_str(), true), (silenced.as_str(), true)] {
        let expected = unscanned().or_else(|| refused.then(|| SECRET.to_owned()));
        let found = message_leaks(root, text, SCANNER);
        assert_eq!(found, expected.into_iter().collect::<Vec<_>>());
    }
    let unstarted = message_leaks(root, "A plain title\n", "no-such-program-for-the-gate");
    let why = crate::failure(std::process::Command::new("no-such-program-for-the-gate").status());
    assert_eq!(unstarted, [format!("no-such-program-for-the-gate did not start: {why}")]);
    Ok(())
}

const MADE_UP_SCANNER: &str = "!scan() { printf '%s\\n' \"$@\" > .git/asked; ! grep -q hidden-key; }; scan";

#[test]
fn what_a_scanner_answers_decides_whether_a_commit_message_holds_a_secret() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    git(root, &["config", "alias.stdin", MADE_UP_SCANNER])?;
    for (text, expected) in [("A plain title\n", vec![]), ("A title\n\nby hidden-key\n", vec![SECRET]), ("", vec![])] {
        assert_eq!(message_leaks(root, text, "git"), expected, "{text}");
    }
    let asked = std::fs::read_to_string(root.join(".git/asked"))?;
    let words = ["--no-banner", "--redact", "--log-level", "warn", "--ignore-gitleaks-allow"];
    assert_eq!(asked.lines().collect::<Vec<_>>(), words);
    Ok(())
}

#[test]
fn a_path_of_a_machine_is_named_by_its_line_in_the_tree_and_as_staged() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n")?;
    put(root, "docs/page.md", "plain\nD:/work/notes.md")?;
    put(root, "LICENSE", "Copyright Hidden Name\nD:/work/notes.md")?;
    git(root, &["add", "docs", "LICENSE"])?;
    let expected = |how: &str| {
        let named = format!("LICENSE{how} holds private word 1 {LISTED}");
        [named, format!("LICENSE:2: {TRACED}"), format!("docs/page.md:2: {TRACED}")]
    };
    assert_eq!(private::faults(root), expected(""));
    assert_eq!(xtask::staged::faults(root), expected(" as staged"));
    Ok(())
}

#[test]
fn what_git_cuts_from_a_message_begins_at_the_line_of_the_scissors() {
    let scissors = "------------------------ >8 ------------------------";
    let cut = format!("A title\n\n# {scissors}\n# Do not modify or remove the line above.\n+more\n");
    assert_eq!(private::kept(&cut), "A title\n\n");
    assert_eq!(private::kept(&format!("; {scissors}\r\nbelow")), "");
    for whole in [
        format!("A title\n\n# {scissors} and more\nbelow\n"),
        format!("{scissors}\nbelow\n"),
        "no line break".to_owned(),
    ] {
        assert_eq!(private::kept(&whole), whole);
    }
}

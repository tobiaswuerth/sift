use std::path::Path;
use std::time::Duration;

use tempfile::tempdir;
use xtask::machines::TRACED;
use xtask::private::{
    self, LISTED, MACHINE_NAMED, MISSING, PUBLIC, SCANNER, SECRET, Spared, UNREMOVED, UNVERSIONED, UNWRITTEN, WIDE,
    message_leaks, open,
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
    let coloured = |unit: fn(u32) -> [u8; 4]| -> Vec<u8> {
        "\u{feff}a \u{1b}[1mlog\u{1b}[0m\u{c}".chars().flat_map(|letter| unit(u32::from(letter))).collect()
    };
    std::fs::write(root.join("widest.log"), coloured(u32::to_be_bytes))?;
    std::fs::write(root.join("widest.txt"), coloured(u32::to_le_bytes))?;
    std::fs::write(root.join("later.bin"), b"\x00one\n\xff\xfetwo")?;
    std::fs::write(root.join("sound.mp1"), b"\xff\xfe\x90\x00\x00\x00rest")?;
    put(root, "marked.md", "\u{feff}saved as UTF-8")?;
    let named = |how: &str| {
        let both = ["big.txt", "little.txt"];
        let both = both.map(|path| [format!("{path}{how} holds private word 1 {LISTED}"), format!("{path} {WIDE}")]);
        [both.concat(), ["widest.log", "widest.txt"].map(|path| format!("{path} {WIDE}")).to_vec()].concat()
    };
    assert_eq!(private::faults(root), named(""));
    git(root, &["add", "."])?;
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
    let absent = unscanned();
    for (text, refused) in [("A plain title\n", false), (secret.as_str(), true), (silenced.as_str(), true)] {
        let expected = absent.clone().or_else(|| refused.then(|| SECRET.to_owned()));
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
    let words = ["--no-banner", "--redact", "--verbose", "--log-level", "warn", "--ignore-gitleaks-allow"];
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

#[test]
fn a_private_word_is_found_across_a_line_end_and_behind_letters_nobody_sees() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    put(root, ".git/info/private", "hidden name\n\u{200b}\nharbour\u{200b}side  inn\n")?;
    let spellings = ["Hidden\nName", "hidden \r\n\t name", "hidden\u{a0}name", "HIDDEN\n\nNAME"];
    for text in spellings {
        put(root, "docs/page.md", &format!("one\nby {text}, once\n"))?;
        assert_eq!(private::faults(root), [format!("docs/page.md holds private word 1 {LISTED}")], "{text:?}");
        let said = private::message_faults(root, &format!("A title\n\nby {text}\n"));
        assert_eq!(said, [format!("the commit message holds private word 1 {LISTED}")], "{text:?}");
    }
    put(root, "docs/page.md", "at the Harbourside Inn")?;
    assert_eq!(private::faults(root), [format!("docs/page.md holds private word 2 {LISTED}")]);
    for text in ["hiddenname", "hidden, name", "hidden\n- name", "hidden the name"] {
        put(root, "docs/page.md", text)?;
        assert_eq!(private::faults(root), Vec::<String>::new(), "{text:?}");
    }
    put(root, ".git/info/private", "\u{200b}\n")?;
    assert_eq!(private::faults(root), [MISSING]);
    Ok(())
}

#[test]
fn a_letter_that_shows_nothing_parts_no_private_word_and_one_that_shows_does() {
    let words = ["hidden name".to_owned()];
    let found = |letter: char| private::held(format!("by hid{letter}den name").as_bytes(), &words).len();
    let unseen = "\u{ad}\u{34f}\u{61c}\u{180e}\u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\u{202a}\u{202e}\u{2060}\u{2061}\u{2064}\
                  \u{2066}\u{2069}\u{fe00}\u{fe0f}\u{feff}";
    let seen = "\u{ac}\u{ae}\u{34e}\u{350}\u{61b}\u{61d}\u{180d}\u{180f}\u{200a}\u{2010}\u{2029}\u{202f}\u{205f}\u{2065}\u{206a}\
                \u{fdff}\u{fe10}\u{fefe}\u{ff00}";
    assert_eq!(unseen.chars().filter(|letter| found(*letter) != 1).collect::<Vec<_>>(), []);
    assert_eq!(seen.chars().filter(|letter| found(*letter) != 0).collect::<Vec<_>>(), []);
}

pub(crate) fn scans(root: &Path) -> std::io::Result<Vec<String>> {
    let entries: Vec<std::fs::DirEntry> = std::fs::read_dir(root.join(".git"))?.collect::<Result<_, _>>()?;
    let names = entries.iter().map(|entry| entry.file_name().to_string_lossy().into_owned());
    let mut found: Vec<String> = names.filter(|name| name.starts_with("sift-scanned")).collect();
    found.sort();
    Ok(found)
}

const MEETING_SCANNER: &str = "!scan() { : > .git/met-$$; until set -- .git/met-*; [ $# -ge 2 ]; do :; done; \
                               ls .git > .git/listed-$$; ! grep -q hidden-key; }; scan";

#[test]
fn two_scans_at_once_have_each_a_file_of_its_own_and_read_their_own_text() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    git(root, &["config", "alias.stdin", MEETING_SCANNER])?;
    let (keyed, plain) = std::thread::scope(|scope| {
        let keyed = scope.spawn(|| message_leaks(root, "A title\n\nby hidden-key\n", "git"));
        let plain = message_leaks(root, "A plain title\n", "git");
        (keyed.join().unwrap_or_default(), plain)
    });
    assert_eq!((keyed, plain), (vec![SECRET.to_owned()], Vec::new()));
    let process = std::process::id();
    let both = [0, 1].map(|number| format!("sift-scanned-{process}-{number}"));
    let entries: Vec<std::fs::DirEntry> = std::fs::read_dir(root.join(".git"))?.collect::<Result<_, _>>()?;
    let lists = entries.iter().filter(|entry| entry.file_name().to_string_lossy().starts_with("listed-"));
    let listed = lists.map(|list| std::fs::read_to_string(list.path())).collect::<Result<Vec<_>, _>>()?;
    let met = |list: &&String| both.iter().all(|name| list.lines().any(|line| line == name));
    assert_eq!((listed.len(), listed.iter().any(|list| met(&list))), (2, true));
    assert_eq!(scans(root)?, [""; 0]);
    Ok(())
}

#[test]
fn a_scan_leaves_the_file_of_another_and_clears_what_a_killed_one_left_an_hour_ago() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    git(root, &["config", "alias.stdin", MADE_UP_SCANNER])?;
    git(root, &["config", "alias.age", "!touch -d 2015-01-01T00:00:00 .git/sift-scanned"])?;
    let own = format!("sift-scanned-{}-0", std::process::id());
    put(root, &format!(".git/{own}"), "by hidden-key")?;
    put(root, ".git/sift-scanned-1-0", "by hidden-key")?;
    crate::aged(&root.join(".git/sift-scanned-1-0"))?;
    std::fs::create_dir(root.join(".git/sift-scanned"))?;
    git(root, &["age"])?;
    assert_eq!(message_leaks(root, "A plain title\n", "git"), Vec::<String>::new());
    assert_eq!(scans(root)?, ["sift-scanned".to_owned(), own.clone()]);
    assert_eq!(std::fs::read_to_string(root.join(".git").join(own))?, "by hidden-key");
    let left = root.join(".git/sift-scanned-1-0");
    put(root, ".git/sift-scanned-1-0", "by hidden-key")?;
    crate::dated(&left, crate::LONG_AGO.saturating_add(Duration::from_hours(1)))?;
    let lock = crate::unreadable(&left)?;
    let found = message_leaks(root, "A plain title\n", "git");
    assert_eq!(found.len(), usize::from(lock.held()));
    assert!(found.iter().all(|fault| fault.contains(&format!("sift-scanned-1-0 {UNREMOVED}: "))));
    Ok(())
}

#[test]
fn a_scan_that_finds_no_place_for_its_file_names_the_place_and_what_to_do() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    crate::repository(root)?;
    git(root, &["config", "alias.stdin", MADE_UP_SCANNER])?;
    let place = |number: usize| root.join(format!(".git/sift-scanned-{}-{number}", std::process::id()));
    for number in 0..63 {
        std::fs::create_dir(place(number))?;
    }
    assert_eq!(message_leaks(root, "by hidden-key", "git"), [SECRET]);
    std::fs::create_dir(place(63))?;
    let found = message_leaks(root, "A plain title\n", "git");
    assert_eq!(found.len(), 1);
    let named = format!("sift-scanned-{}-63 {UNWRITTEN}: ", std::process::id());
    assert!(found.iter().all(|fault| fault.contains(&named)), "{found:?}");
    Ok(())
}

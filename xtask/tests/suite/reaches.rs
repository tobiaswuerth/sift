use xtask::reaches::{self, APART, HOMED, REACH};

use crate::{parsed_faults, source};

fn places(text: &str) -> [xtask::sources::Source; 4] {
    [
        "crates/one/src/a.rs",
        "crates/testkit/src/homes.rs",
        "crates/testkit/src/other.rs",
        "crates/one/tests/suite/main.rs",
    ]
    .map(|path| source(path, text))
}

#[test]
fn a_test_sets_homes_only_through_the_test_kit_and_names_no_real_machine() {
    let text = "fn f() {\nlet at = \"APPDATA\";\nlet far = \"E:/data\";\nlet near = \"\\\\\\\\server\\\\share\";\nlet fine = \"e:\";\n}";
    let mut expected = vec![
        format!("crates/testkit/src/homes.rs:3: a drive letter: {REACH}"),
        format!("crates/testkit/src/homes.rs:4: a share: {REACH}"),
    ];
    for path in ["crates/testkit/src/other.rs", "crates/one/tests/suite/main.rs"] {
        expected.extend([
            format!("{path}:2: APPDATA: {HOMED}"),
            format!("{path}:3: a drive letter: {REACH}"),
            format!("{path}:4: a share: {REACH}"),
        ]);
    }
    assert_eq!(parsed_faults(&places(text), reaches::faults), expected);
}

#[test]
fn a_home_or_a_machines_path_is_named_however_it_is_written() {
    let path = "crates/one/tests/suite/homes.rs";
    let text = "use std::env::temp_dir as away;
fn f(command: &mut Command) {
    command.env(\"LocalAppData\", 1).env(\"UserProfile\", 1).env(\"HOME\", 1).env(\"xdg_data_home\", 1).env(SIFT4_HOME, 1);
    command.env_clear().env_remove(\"PATH\");
    let near = (r\"\\\\server\\share\", std::env::home_dir());
    assert_eq!(('\"', \"c:\\\\Users\", b\"/home/one\", c\"/mnt/d\", \"/Users/two\"), near);
    let fine = (r\"\\\\?\\\", \"at home\", \"home\", temp_dirs, \"a/home/b\", \"https://example.org\", c\"1:/\", b\"\\xff\", 7);
}";
    let homed = [(3, "APPDATA"), (3, "USERPROFILE"), (3, "HOME"), (3, "XDG_"), (3, "SIFT4_HOME"), (4, "env_clear")];
    let homed = homed.iter().chain(&[(4, "env_remove")]).map(|(at, what)| format!("{path}:{at}: {what}: {HOMED}"));
    let far = [(5, "a share"), (5, "home_dir"), (6, "a drive letter"), (6, "/home/"), (6, "/mnt/"), (6, "/Users/")];
    let far = far.iter().map(|(at, what)| format!("{path}:{at}: {what}: {REACH}"));
    let imported = std::iter::once(format!("{path}:1: temp_dir: {REACH}"));
    let expected: Vec<String> = imported.chain(homed).chain(far).collect();
    assert_eq!(parsed_faults(&[source(path, text)], reaches::faults), expected);
    let gate = source("xtask/tests/suite/homes.rs", text);
    assert_eq!(parsed_faults(&[gate], reaches::faults), Vec::<String>::new());
}

#[test]
fn a_test_starts_git_only_through_the_helper_that_keeps_the_commits_repository_from_it() {
    let direct = "fn made(root: &Path) {\n    Command::new(\"git\").arg(\"init\").current_dir(root);\n}";
    let helped = "fn made(root: &Path) {\n    crate::git(root).arg(\"init\");\n    Command::new(\"cargo\");\n}";
    let sources = [
        source("xtask/tests/suite/main.rs", direct),
        source("xtask/tests/suite/private.rs", direct),
        source("xtask/tests/suite/staged.rs", helped),
        source("crates/one/tests/suite/main.rs", direct),
        source("crates/testkit/src/homes.rs", direct),
        source("xtask/src/files.rs", direct),
    ];
    let expected = [
        format!("xtask/tests/suite/private.rs:2: git: {APART}"),
        format!("crates/one/tests/suite/main.rs:2: git: {APART}"),
        format!("crates/testkit/src/homes.rs:2: git: {APART}"),
    ];
    assert_eq!(parsed_faults(&sources, reaches::faults), expected);
}

#[test]
fn git_is_known_by_any_name_of_the_program_and_of_what_starts_it() {
    let shared = "pub(crate) const SHARED: &str = \"git\";\npub(crate) static OTHER: &str = \"cargo\";";
    let text = "use std::process::Command as Starter;
use xtask::children::program;
const NAMED: &str = \"C:\\\\tools\\\\Git.EXE\";
fn f() {
    Starter::new(NAMED);
    Starter::new(
        \"git\",
    );
    let chosen = \"git\";
    let again = chosen.to_owned();
    assert!(Starter::new(&again).status().is_ok());
    program(\"/usr/bin/git\");
    Starter::new(crate::SHARED);
    Starter::new(format!(\"{}\", \"git\"));
    Starter::new(crate::OTHER).arg(\"git\");
    program(\"gitleaks\");
    started(\"git\");
    (chosen)(\"git\");
}";
    let elsewhere = "fn f(chosen: &str, again: &str) { Command::new(chosen); Command::new(again); Command::new(); }";
    let path = "xtask/tests/suite/a.rs";
    let sources = [
        source("xtask/tests/suite/shared.rs", shared),
        source(path, text),
        source("xtask/tests/suite/b.rs", elsewhere),
        source("xtask/tests/suite/c.rs", "use std::process::Command;\nfn f() { Command::new(crate::SHARED); }"),
    ];
    let own = [5, 6, 11, 12, 13, 14].map(|at| format!("{path}:{at}: git: {APART}"));
    let expected: Vec<String> = own.into_iter().chain([format!("xtask/tests/suite/c.rs:2: git: {APART}")]).collect();
    assert_eq!(parsed_faults(&sources, reaches::faults), expected);
}

#[test]
fn a_name_given_with_its_type_hides_git_from_nothing() {
    let typed = "fn made(root: &Path) {\n    let named: &str = \"git\";\n    Command::new(named).arg(\"init\").current_dir(root);\n}";
    let other =
        "fn made(root: &Path) {\n    let named: &str = \"cargo\";\n    Command::new(named).current_dir(root);\n}";
    let sources = [source("xtask/tests/suite/private.rs", typed), source("xtask/tests/suite/staged.rs", other)];
    assert_eq!(parsed_faults(&sources, reaches::faults), [format!("xtask/tests/suite/private.rs:3: git: {APART}")]);
}

#[test]
fn git_held_in_a_static_is_git_still() {
    let text = "static NAMED: &str = \"git\";\nfn f() { Command::new(NAMED); }";
    let sources = [source("xtask/tests/suite/private.rs", text)];
    assert_eq!(parsed_faults(&sources, reaches::faults), [format!("xtask/tests/suite/private.rs:2: git: {APART}")]);
}

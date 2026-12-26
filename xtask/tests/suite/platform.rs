use std::cell::RefCell;
use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::tempdir;
use xtask::commands::{self, USAGE};
use xtask::programs::{self, Handed};
use xtask::proof::{self, Selection, Tool};
use xtask::steps::Gate;
use xtask::syntax::{self, Platform};
use xtask::{ledger, sources};

use crate::proof::project;
use crate::{Heard, Tested, fail, heard, pass, put};

const WRONG_HOST: &str = "mutants for one platform run on a host of that platform: the Linux-only ones run in WSL";
const UNADOPTED: &str = "has no ledger yet: the reviewer adopts it with `cargo xtask adopt PACKAGE`";
const CODE: &str = "#[cfg(unix)]\nfn on_unix() {}\n#[cfg(not(windows))]\nfn not_windows() {}\n#[cfg(windows)]\nfn on_windows() {}\n#[cfg(not(unix))]\nfn not_unix() {}\n#[cfg(feature = \"odd\")]\nfn odd() {}\n#[must_use]\nfn plain() {}\n#[must_use]\n#[cfg(unix)]\nfn later() {}\nfn bare() {}\n#[cfg(windows)]\nimpl Thing { fn born_on_windows() {} }\nimpl Thing { fn born_everywhere() {} }\n#[cfg(unix)]\nmod hidden { fn nested() {} }\n#[cfg(unix)]\ntrait Hidden { fn promised() {} }\n";
const BOTH: &str = "#[cfg(unix)]\nfn only_unix() {}\n#[cfg(windows)]\nfn only_windows() {}\nfn both() {}\n";
const BOTH_CHANGED: &str =
    "#[cfg(unix)]\nfn only_unix() {}\n#[cfg(windows)]\nfn only_windows() {}\nfn both() { let _ = 1; }\n";

fn adopted(root: &Path) -> Heard {
    heard(|say| proof::adopt(root, "crates/one", say))
}

fn row(text: &str, name: &str) -> String {
    let wanted = format!(" {name}");
    text.lines().find(|line| line.ends_with(&wanted)).unwrap_or_default().to_owned()
}

fn ledger_text(root: &Path) -> Result<String, std::io::Error> {
    fs::read_to_string(root.join("proof/ledger/one.txt"))
}

fn host_names() -> (&'static str, &'static str) {
    if Platform::host() == Platform::Windows { ("only_windows", "only_unix") } else { ("only_unix", "only_windows") }
}

#[test]
fn platforms_name_the_system_a_function_is_built_on() -> Tested {
    assert_eq!(Platform::from_os("windows"), Platform::Windows);
    assert_eq!(Platform::from_os("linux"), Platform::Unix);
    assert_eq!(Platform::host(), Platform::from_os(std::env::consts::OS));
    assert!(Platform::Any.built_on(Platform::Windows));
    assert!(Platform::Any.built_on(Platform::Unix));
    assert!(Platform::Windows.built_on(Platform::Windows));
    assert!(!Platform::Windows.built_on(Platform::Unix));
    assert!(Platform::Unix.built_on(Platform::Unix));
    assert!(!Platform::Unix.built_on(Platform::Windows));
    let folder = tempdir()?;
    let root = folder.path();
    project(root, CODE)?;
    let sources = sources::read(root)?;
    let trees = syntax::parse(&sources);
    let known = ledger::known(&trees.parsed);
    let mut found: Vec<_> = known.iter().map(|one| (one.name.as_str(), one.platform)).collect();
    found.sort_by(|one, other| one.0.cmp(other.0));
    let wanted = [
        ("bare", Platform::Any),
        ("born_everywhere", Platform::Any),
        ("born_on_windows", Platform::Windows),
        ("later", Platform::Unix),
        ("nested", Platform::Unix),
        ("not_unix", Platform::Windows),
        ("not_windows", Platform::Unix),
        ("odd", Platform::Any),
        ("on_unix", Platform::Unix),
        ("on_windows", Platform::Windows),
        ("plain", Platform::Any),
        ("promised", Platform::Unix),
    ];
    assert_eq!(found, wanted);
    Ok(())
}

#[test]
fn proving_and_mutating_skip_functions_another_platform_builds() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    project(root, BOTH)?;
    assert!(adopted(root).green);
    let (host_name, other_name) = host_names();
    let seen = RefCell::new(String::new());
    let caught = |_: &Path, selection: &Selection| {
        *seen.borrow_mut() = selection.pattern.clone();
        Some(0)
    };
    let tool = Tool { root, mutate: &caught, excused: &[] };
    assert!(heard(|say| proof::prove(&tool, "crates/one", say)).green);
    let first = seen.borrow().clone();
    assert!(first.contains(host_name), "{first}");
    assert!(first.contains("both"), "{first}");
    assert!(!first.contains(other_name), "{first}");
    let after = ledger_text(root)?;
    assert!(!row(&after, host_name).starts_with('~'));
    assert!(!row(&after, "both").starts_with('~'));
    assert!(row(&after, other_name).starts_with('~'));
    project(root, BOTH_CHANGED)?;
    assert!(heard(|say| proof::mutants(&tool, &[], say)).green);
    let second = seen.borrow().clone();
    assert!(second.contains("both"), "{second}");
    assert!(!second.contains(other_name), "{second}");
    let done = ledger_text(root)?;
    assert!(!row(&done, "both").starts_with('~'));
    assert!(row(&done, other_name).starts_with('~'));
    Ok(())
}

#[test]
fn one_platform_mutants_settle_only_inherited_functions_of_that_platform() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    project(root, BOTH)?;
    assert!(adopted(root).green);
    let host = Platform::host();
    let other = Platform::from_os(if host == Platform::Windows { "linux" } else { "windows" });
    let (host_name, other_name) = host_names();
    let seen = RefCell::new(String::new());
    let caught = |_: &Path, selection: &Selection| {
        *seen.borrow_mut() = selection.pattern.clone();
        Some(0)
    };
    let tool = Tool { root, mutate: &caught, excused: &[] };
    assert_eq!(heard(|say| proof::platform_mutants(&tool, other, say)), fail(&[WRONG_HOST]));
    let unadopted = format!("crates/one {UNADOPTED}");
    let fresh = tempdir()?;
    let (cfg, name) = if host == Platform::Windows { ("windows", "only_windows") } else { ("unix", "only_unix") };
    project(fresh.path(), &format!("#[cfg({cfg})]\nfn {name}() {{}}\n"))?;
    let fresh_tool = Tool { root: fresh.path(), mutate: &caught, excused: &[] };
    assert_eq!(heard(|say| proof::platform_mutants(&fresh_tool, host, say)), fail(&[unadopted.as_str()]));
    assert!(heard(|say| proof::platform_mutants(&tool, host, say)).green);
    let first = seen.borrow().clone();
    assert!(first.contains(host_name), "{first}");
    assert!(!first.contains("both"), "{first}");
    assert!(!first.contains(other_name), "{first}");
    let after = ledger_text(root)?;
    assert!(!row(&after, host_name).starts_with('~'));
    assert!(row(&after, "both").starts_with('~'));
    assert!(row(&after, other_name).starts_with('~'));
    Ok(())
}

#[test]
fn changed_platform_functions_are_mutated_by_their_platform_command() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let (cfg, name) =
        if Platform::host() == Platform::Windows { ("windows", "only_windows") } else { ("unix", "only_unix") };
    let code = format!("#[cfg({cfg})]\nfn {name}() {{}}\n");
    let changed = format!("#[cfg({cfg})]\nfn {name}() {{ let _ = 1; }}\n");
    project(root, &code)?;
    assert!(adopted(root).green);
    project(root, &changed)?;
    let seen = RefCell::new(String::new());
    let caught = |_: &Path, selection: &Selection| {
        *seen.borrow_mut() = selection.pattern.clone();
        Some(0)
    };
    let tool = Tool { root, mutate: &caught, excused: &[] };
    assert!(heard(|say| proof::platform_mutants(&tool, Platform::host(), say)).green);
    let text = seen.borrow().clone();
    assert!(text.contains(name), "{text}");
    let done = ledger_text(root)?;
    assert!(!row(&done, name).starts_with('~'));
    Ok(())
}

#[test]
fn survivors_outside_the_chosen_functions_are_ignored() -> Tested {
    let host = Platform::host();
    let (host_name, other_name) = host_names();
    let (host_line, other_line) = if host == Platform::Windows { (4, 2) } else { (2, 4) };
    let outside = format!("crates/one/src/lib.rs:{other_line}:1: replace {other_name} with 1\n");
    let folder = tempdir()?;
    project(folder.path(), BOTH)?;
    assert!(adopted(folder.path()).green);
    let ignored = |base: &Path, _: &Selection| -> Option<i32> {
        if crate::put(base, "target/mutants.out/missed.txt", &outside).is_err() {
            return None;
        }
        Some(2)
    };
    let tool = Tool { root: folder.path(), mutate: &ignored, excused: &[] };
    assert_eq!(heard(|say| proof::platform_mutants(&tool, host, say)), pass(&["1 functions are mutated"]));
    let done = ledger_text(folder.path())?;
    assert!(!row(&done, host_name).starts_with('~'));
    let inside = format!("crates/one/src/lib.rs:{host_line}:1: replace {host_name} with 1\n");
    let folder2 = tempdir()?;
    project(folder2.path(), BOTH)?;
    assert!(adopted(folder2.path()).green);
    let shown = |base: &Path, _: &Selection| -> Option<i32> {
        if crate::put(base, "target/mutants.out/missed.txt", &inside).is_err() {
            return None;
        }
        Some(2)
    };
    let second_tool = Tool { root: folder2.path(), mutate: &shown, excused: &[] };
    let failed = heard(|say| proof::platform_mutants(&second_tool, host, say));
    let wanted = [
        "1 functions are mutated".to_owned(),
        inside.trim().to_owned(),
        "mutants survived: add the test that tells each from the original".to_owned(),
    ];
    assert_eq!(failed.said, wanted);
    Ok(())
}

#[test]
fn the_tests_under_mutation_are_told_where_each_built_program_lies_and_nothing_for_one_that_cannot_be_built() -> Tested
{
    let selection = Selection { files: vec!["crates/one/src/lib.rs".to_owned()], pattern: "one".to_owned() };
    let folder = tempdir()?;
    let suffix = std::env::consts::EXE_SUFFIX;
    put(folder.path(), &format!("target/debug/sift-model{suffix}"), "a built worker")?;
    put(folder.path(), &format!("target/debug/sift-convert{suffix}"), "a built converter")?;
    let lying = |root: &Path, name: &str| root.join("target/debug").join(format!("{name}{suffix}"));
    let both = [
        Handed { name: "SIFT_TEST_MODEL", path: lying(folder.path(), "sift-model") },
        Handed { name: "SIFT_TEST_CONVERT", path: lying(folder.path(), "sift-convert") },
    ];
    assert_eq!(programs::handed(folder.path(), None), both);
    assert_eq!(proof::mutate(folder.path(), None, &selection), Some(1));
    let empty = tempdir()?;
    assert_eq!(programs::handed(empty.path(), None), []);
    assert_eq!(proof::mutate(empty.path(), None, &selection), Some(1));
    let crate_root = tempdir()?;
    put(
        crate_root.path(),
        "Cargo.toml",
        "[package]\nname = \"sift-infer\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[[bin]]\nname = \"sift-model\"\npath = \"src/main.rs\"\n",
    )?;
    put(crate_root.path(), "src/main.rs", "fn main() {}\n")?;
    let locked = Command::new("cargo").current_dir(crate_root.path()).arg("generate-lockfile").status()?;
    assert!(locked.success());
    let made = [Handed { name: "SIFT_TEST_MODEL", path: lying(crate_root.path(), "sift-model") }];
    assert_eq!(programs::handed(crate_root.path(), None), made);
    let elsewhere = lying(&crate_root.path().join("elsewhere"), "sift-model");
    assert!(!elsewhere.exists());
    assert_eq!(proof::mutate(crate_root.path(), Some("elsewhere/target".as_ref()), &selection), Some(0));
    assert!(elsewhere.is_file());
    let named = [Handed { name: "SIFT_TEST_MODEL", path: elsewhere }];
    assert_eq!(programs::handed(crate_root.path(), Some("elsewhere/target".as_ref())), named);
    Ok(())
}

#[test]
fn the_mutants_command_takes_a_platform_word_and_refuses_another() -> Tested {
    let clock = crate::Ticking::started();
    let gate = Gate { full: &[], bar: &[], alone: &[], clock: &clock };
    let host = if std::env::consts::OS == "windows" { "windows" } else { "unix" };
    let other = if host == "windows" { "unix" } else { "windows" };
    let folder = tempdir()?;
    let root = folder.path();
    let call = |words: &[&str], base: &Path| -> Heard {
        let owned: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        heard(|say| commands::run(&owned, base, &gate, say))
    };
    crate::repository(root)?;
    project(root, "fn alpha() {}\n")?;
    assert!(call(&["mutants", host], root).green);
    assert!(call(&["adopt", "crates/one"], root).green);
    assert!(call(&["mutants", host], root).green);
    assert_eq!(call(&["mutants", other], root), fail(&[WRONG_HOST]));
    assert_eq!(call(&["mutants", "macos"], root), fail(&[USAGE]));
    let absent = tempdir()?;
    crate::repository(absent.path())?;
    assert!(!call(&["mutants", host], absent.path()).green);
    put(root, "proof/ledger/one.txt", "broken\n")?;
    let unread = call(&["mutants", host], root);
    assert!(!unread.green);
    assert!(unread.said.first().is_some_and(|said| said.starts_with("the ledger cannot be read:")));
    Ok(())
}

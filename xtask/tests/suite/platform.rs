use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::tempdir;
use xtask::commands::{self, USAGE};
use xtask::mutations::{self, Selection};
use xtask::programs::{self, Handed};
use xtask::proof;
use xtask::steps::Gate;
use xtask::syntax::{self, Platform};
use xtask::{ledger, sources};

use crate::mutations::{Ended, MISSED, caught, ended, tool};
use crate::proof::project;
use crate::{Heard, Tested, fail, failure, heard, pass, put};

const WRONG_HOST: &str = "mutants for one platform run on a host of that platform: the Linux-only ones run in WSL";
const UNADOPTED: &str = "has no ledger: where it had one, the reviewer restores its file under proof/ledger/ from git, and where it is new, adopts it with `cargo xtask adopt PACKAGE`";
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

fn chosen(rows: &str) -> String {
    format!(r"^(?:crates/one/src/lib\.rs:(?:{rows})):")
}

fn host_row() -> &'static str {
    if Platform::host() == Platform::Windows { "4" } else { "2" }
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
    let caught = |at: &Path, selection: &Selection| {
        *seen.borrow_mut() = selection.pattern.clone();
        caught(at, selection)
    };
    let proving = tool(root, &caught);
    assert!(heard(|say| proof::prove(&proving, "crates/one", say)).green);
    assert_eq!(*seen.borrow(), chosen(&format!("{}|5", host_row())));
    let after = ledger_text(root)?;
    assert!(!row(&after, host_name).starts_with('~'));
    assert!(!row(&after, "both").starts_with('~'));
    assert!(row(&after, other_name).starts_with('~'));
    project(root, BOTH_CHANGED)?;
    assert!(heard(|say| proof::mutants(&proving, &[], say)).green);
    assert_eq!(*seen.borrow(), chosen("5"));
    let done = ledger_text(root)?;
    assert!(!row(&done, "both").starts_with('~'));
    assert!(row(&done, other_name).starts_with('~'));
    let elsewhere = "crates/one: 3 functions, and none that this platform builds owes its mutants; 1 that only \
                     another platform builds do: `cargo xtask mutants PLATFORM` runs them there";
    assert_eq!(heard(|say| proof::prove(&proving, "crates/one", say)), pass(&[elsewhere]));
    let whole = "the packages of this tree: 3 functions, and none owes its mutants";
    assert_eq!(heard(|say| proof::mutants(&proving, &[], say)), pass(&[whole]));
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
    let caught = |at: &Path, selection: &Selection| {
        *seen.borrow_mut() = selection.pattern.clone();
        caught(at, selection)
    };
    let proving = tool(root, &caught);
    assert_eq!(heard(|say| proof::platform_mutants(&proving, other, say)), fail(&[WRONG_HOST]));
    let unadopted = format!("crates/one {UNADOPTED}");
    let fresh = tempdir()?;
    let (cfg, name) = if host == Platform::Windows { ("windows", "only_windows") } else { ("unix", "only_unix") };
    project(fresh.path(), &format!("#[cfg({cfg})]\nfn {name}() {{}}\n"))?;
    assert_eq!(
        heard(|say| proof::platform_mutants(&tool(fresh.path(), &caught), host, say)),
        fail(&[unadopted.as_str()])
    );
    assert!(heard(|say| proof::platform_mutants(&proving, host, say)).green);
    assert_eq!(*seen.borrow(), chosen(host_row()));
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
    let caught = |at: &Path, selection: &Selection| {
        *seen.borrow_mut() = selection.pattern.clone();
        caught(at, selection)
    };
    let proving = tool(root, &caught);
    assert!(heard(|say| proof::platform_mutants(&proving, Platform::host(), say)).green);
    assert_eq!(*seen.borrow(), chosen("2"));
    let done = ledger_text(root)?;
    assert!(!row(&done, name).starts_with('~'));
    let idle = "built on this platform alone: 1 functions, and none owes its mutants";
    assert_eq!(heard(|say| proof::platform_mutants(&proving, Platform::host(), say)), pass(&[idle]));
    Ok(())
}

#[test]
fn survivors_outside_the_chosen_functions_are_ignored() -> Tested {
    let host = Platform::host();
    let (host_name, other_name) = host_names();
    let other_row = if host == Platform::Windows { "2" } else { "4" };
    let line = |row: &str, name: &str| format!("crates/one/src/lib.rs:{row}:5: replace {name} with ()");
    let (outside, inside) = (line(other_row, other_name), line(host_row(), host_name));
    let survived = "mutants survived: add the test that tells each from the original";
    let cases = [
        (&outside, pass(&["1 functions are mutated"]), false),
        (&inside, fail(&["1 functions are mutated", inside.as_str(), survived]), true),
    ];
    for (missed, expected, debt) in cases {
        let folder = tempdir()?;
        let root = folder.path();
        project(root, BOTH)?;
        assert!(adopted(root).green);
        let ending =
            |at: &Path, selection: &Selection| ended(at, selection, &[Ended { line: missed, summary: MISSED }]);
        assert_eq!(heard(|say| proof::platform_mutants(&tool(root, &ending), host, say)), expected);
        assert_eq!(row(&ledger_text(root)?, host_name).starts_with('~'), debt);
    }
    Ok(())
}

const PROGRAMS: &str = "[package]\nname = \"sift-infer\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[[bin]]\nname = \"sift-model\"\npath = \"src/main.rs\"\n";

fn programs(root: &Path) -> Tested {
    put(root, "Cargo.toml", "[workspace]\nmembers = [\"infer\", \"convert\"]\nresolver = \"3\"\n")?;
    let convert = PROGRAMS.replace("sift-infer", "sift-convert").replace("sift-model", "sift-convert");
    for (folder, manifest) in [("infer", PROGRAMS), ("convert", convert.as_str())] {
        put(root, &format!("{folder}/Cargo.toml"), manifest)?;
        put(root, &format!("{folder}/src/main.rs"), "fn main() {}\n")?;
    }
    assert!(Command::new("cargo").current_dir(root).args(["generate-lockfile", "--offline"]).status()?.success());
    Ok(())
}

fn lying(folder: &Path, name: &str) -> PathBuf {
    folder.join("debug").join(format!("{name}{}", std::env::consts::EXE_SUFFIX))
}

#[test]
fn a_program_that_lies_in_the_build_folder_is_built_anew_before_it_is_handed_on() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    programs(root)?;
    let target = root.join("elsewhere");
    let model = lying(&target, "sift-model");
    put(&target, "debug/kept", "")?;
    fs::write(&model, "a stale worker")?;
    let handed = [
        Handed { name: "SIFT_TEST_MODEL", path: model.clone() },
        Handed { name: "SIFT_TEST_CONVERT", path: lying(&target, "sift-convert") },
    ];
    assert_eq!(programs::handed(root, Some("elsewhere".as_ref()))?, handed);
    assert_ne!(fs::read(model)?, b"a stale worker");
    assert!(handed.iter().all(|program| program.path.is_file()));
    Ok(())
}

#[test]
fn a_program_that_cannot_be_built_is_named_and_no_mutant_runs() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    programs(root)?;
    put(root, "convert/src/main.rs", "fn main() { broken }\n")?;
    let unbuilt = "sift-convert cannot be built, and the tests under mutation start it";
    let selection =
        Selection { files: vec!["infer/src/main.rs".to_owned()], pattern: "nothing".to_owned(), alone: false };
    assert_eq!(failure(mutations::mutate(root, None, &selection)), unbuilt);
    assert!(!root.join("target/mutants.out").exists());
    let empty = tempdir()?;
    let first = unbuilt.replace("sift-convert", "sift-model");
    assert_eq!(failure(mutations::cargo_mutants(empty.path(), &selection)), first);
    Ok(())
}

#[test]
fn the_real_mutation_tool_starts_once_the_programs_are_built() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    programs(root)?;
    let selection =
        Selection { files: vec!["infer/src/main.rs".to_owned()], pattern: "nothing".to_owned(), alone: false };
    assert_eq!(mutations::mutate(root, None, &selection)?, 0);
    assert!(root.join("target/mutants.out/mutants.json").is_file());
    Ok(())
}

#[test]
fn the_mutants_command_takes_a_platform_word_and_refuses_another() -> Tested {
    let clock = crate::Ticking::started();
    let gate = Gate { full: &[], bar: &[], clock: &clock };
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
    crate::aged(&root.join("xtask/src/lib.rs"))?;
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

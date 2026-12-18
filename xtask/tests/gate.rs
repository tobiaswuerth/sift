use std::fs;
use std::path::Path;
use std::process::Command;

use xtask::bans::{BANS, Ban};
use xtask::layers::{ORDER, Package, SUPPORT};
use xtask::sources::Source;
use xtask::steps::{Check, STEPS, Step};
use xtask::{USAGE, bans, comments, duplicates, idioms, layers, methods, names, run, sizes, sources, structure};

type Tested = Result<(), Box<dyn std::error::Error>>;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or(Path::new("."))
}

fn source(path: &str, text: &str) -> Source {
    Source { path: path.to_owned(), lines: text.lines().map(str::to_owned).collect() }
}

fn ran(arguments: &[&str], steps: &[Step]) -> (bool, Vec<String>) {
    let arguments: Vec<String> = arguments.iter().map(|argument| (*argument).to_owned()).collect();
    let mut said = Vec::new();
    let green = run(&arguments, root(), steps, &mut |text| said.push(text.to_owned()));
    (green, said)
}

const fn command(name: &'static str, program: &'static str, arguments: &'static [&'static str]) -> Step {
    Step { name, check: Check::Command { program, arguments, environment: &[("SIFT_GATE_TEST", "1")] } }
}

#[test]
fn the_gate_runs_the_steps_named_and_fails_when_one_fails() {
    let steps = [
        command("passes", "cargo", &["--version"]),
        command("fails", "cargo", &["no-such-command"]),
        command("absent", "no-such-program", &[]),
    ];
    assert_eq!(ran(&["gate", "passes"], &steps), (true, vec!["pass passes".to_owned()]));
    let (green, said) = ran(&["gate"], &steps);
    assert!(!green);
    assert_eq!(said.first().map(String::as_str), Some("pass passes"));
    assert_eq!(said.get(1).map(String::as_str), Some("FAIL fails"));
    assert!(said.get(2).is_some_and(|line| line.starts_with("no-such-program did not start: ")));
    assert_eq!(said.last().map(String::as_str), Some("FAIL absent"));
    for arguments in [&[][..], &["gate", "unknown"], &["other"], &["other", "passes"]] {
        assert_eq!(ran(arguments, &steps), (false, vec![USAGE.to_owned()]));
    }
    let names: Vec<&str> = STEPS.iter().map(|step| step.name).collect();
    assert_eq!(
        names,
        ["format", "lint", "structure", "dependencies", "unused", "secrets", "tests", "package", "packaged"]
    );
}

#[test]
fn the_structure_of_this_workspace_holds() -> Tested {
    assert_eq!(structure(root()), Vec::<String>::new());
    let structured = [Step { name: "structure", check: Check::Structure }];
    assert_eq!(ran(&["gate"], &structured), (true, vec!["pass structure".to_owned()]));
    let binary = env!("CARGO_BIN_EXE_xtask");
    assert_eq!(Command::new(binary).args(["gate", "structure"]).output()?.status.code(), Some(0));
    let refused = Command::new(binary).output()?;
    assert_eq!((refused.status.code(), String::from_utf8_lossy(&refused.stderr).trim()), (Some(1), USAGE));
    Ok(())
}

#[test]
fn a_workspace_that_cannot_be_read_fails_its_structure() -> Tested {
    let missing = structure(Path::new("no-such-workspace"));
    assert!(
        missing.first().is_some_and(|fault| fault.starts_with("the sources under no-such-workspace cannot be read: "))
    );
    let folder = tempfile::tempdir()?;
    fs::create_dir_all(folder.path().join("crates/one/src"))?;
    fs::create_dir_all(folder.path().join("xtask"))?;
    fs::write(folder.path().join("crates/one/src/lib.rs"), "pub fn unused() {}\n")?;
    fs::write(folder.path().join("crates/one/notes.txt"), "not a source")?;
    let faults = structure(folder.path());
    assert!(faults.first().is_some_and(|fault| fault.starts_with("cargo metadata was unreadable: ")));
    assert_eq!(
        faults.get(1).map(String::as_str),
        Some("crates/one/src/lib.rs:1: unused is public and unused: remove it or use it")
    );
    let structured = [Step { name: "structure", check: Check::Structure }];
    let mut said = Vec::new();
    assert!(!run(&["gate".to_owned()], folder.path(), &structured, &mut |text| said.push(text.to_owned())));
    assert_eq!(said.len(), 3);
    let read = sources::read(folder.path())?;
    assert_eq!(read.iter().map(|source| source.path.as_str()).collect::<Vec<_>>(), ["crates/one/src/lib.rs"]);
    assert!(layers::packages("no-such-program", root()).is_err_and(|fault| fault.contains("did not start")));
    assert!(layers::packages("rustc", root()).is_err_and(|fault| fault.starts_with("rustc metadata was unreadable: ")));
    Ok(())
}

fn package(name: &str, needs: &[&str]) -> Package {
    Package { name: name.to_owned(), needs: needs.iter().map(|need| (*need).to_owned()).collect() }
}

#[test]
fn a_crate_depends_only_on_lower_layers() -> Tested {
    let sound = [
        package("sift-core", &["blake3"]),
        package("sift-store", &["sift-core"]),
        package("sift-cli", &["sift-core", "sift-search", "clap"]),
        package(SUPPORT, &["sift-sync"]),
        package("xtask", &["serde_json"]),
    ];
    assert_eq!(layers::faults(&sound), Vec::<String>::new());
    let unsound = [
        package("sift-core", &["sift-store"]),
        package("sift-store", &["sift-store", SUPPORT]),
        package("xtask", &["sift-core"]),
        package("sift-new", &[]),
        package(SUPPORT, &["sift-new"]),
    ];
    let rule = "a crate depends only on lower layers";
    let expected = [
        format!("sift-core must not depend on sift-store: {rule}"),
        format!("sift-store must not depend on sift-store: {rule}"),
        format!("sift-store must not depend on {SUPPORT}: {rule}"),
        format!("xtask must not depend on sift-core: {rule}"),
        "sift-new has no layer: give it a place in ORDER".to_owned(),
        format!("{SUPPORT} must not depend on sift-new: {rule}"),
    ];
    assert_eq!(layers::faults(&unsound), expected);
    assert_eq!(ORDER.first(), Some(&"sift-core"));
    let listed = serde_json::json!({"packages": [
        {"name": "one", "dependencies": [{"name": "a", "kind": null}, {"name": "b", "kind": "dev"}, {"name": "c"}]},
        {"dependencies": 5},
    ]});
    let read = layers::read(&listed);
    let shown: Vec<(&str, &[String])> =
        read.iter().map(|package| (package.name.as_str(), package.needs.as_slice())).collect();
    assert_eq!(shown, [("one", &["a".to_owned(), "c".to_owned()][..]), ("", &[][..])]);
    assert_eq!(layers::read(&serde_json::json!({})).len(), 0);
    let workspace = layers::packages("cargo", root())?;
    assert!(workspace.iter().any(|package| package.name == "sift-store" && package.needs == ["sift-core"]));
    Ok(())
}

#[test]
fn a_module_and_a_type_stay_within_their_limits() {
    let long = "line\n".repeat(sizes::MOST_LINES + 1);
    let sources = [
        source("crates/one/src/long.rs", &long),
        source("crates/one/src/fits.rs", &"line\n".repeat(sizes::MOST_LINES)),
    ];
    assert_eq!(sizes::faults(&sources), ["crates/one/src/long.rs has 401 lines, the most is 400: split the module"]);
    let methods_of = |count: usize| "    pub fn one(&self) {}\n".repeat(count);
    let crowded = format!(
        "impl Crowded {{\n{}    const fn two() {{}}\n        fn nested() {{}}\n}}\nimpl<T: Fn() -> u8> Wide<T>\nwhere\n    T: Send,\n{{\n{}}}\n",
        methods_of(10),
        methods_of(2),
    );
    let split = format!(
        "impl Split {{\n{}}}\nimpl fmt::Display for Split {{\n{}}}\nimpl Empty {{}}\nimpl<Broken {{\n}}\n",
        methods_of(6),
        methods_of(9)
    );
    let more = format!(
        "impl Split {{\n{}}}\npub(crate) trait Wide {{\n{}}}\nstruct Unit;\nimpl Unit;\n",
        methods_of(5),
        methods_of(11)
    );
    let other = format!("impl Split {{\n{}}}\n", methods_of(10));
    let sources = [
        source("crates/one/src/a.rs", &crowded),
        source("crates/one/src/b.rs", &split),
        source("crates/one/tests/c.rs", &more),
        source("crates/two/src/a.rs", &other),
    ];
    let expected = [
        "crates/one: Crowded has 11 methods, the most is 10: split it",
        "crates/one: Split has 11 methods, the most is 10: split it",
        "crates/one: Wide has 13 methods, the most is 10: split it",
    ];
    assert_eq!(methods::faults(&sources), expected);
    assert_eq!(methods::MOST_METHODS, 10);
}

#[test]
fn a_banned_path_is_named_with_what_to_use_instead() {
    let ban =
        [Ban { pattern: "std::fs", within: "crates/", owners: &["crates/one/src/disk.rs"], instead: "use Files" }];
    let sources = [
        source("crates/one/src/disk.rs", "use std::fs;"),
        source("crates/one/src/other.rs", "fn one() {}\nuse std::fs::File;"),
        source("crates/one/tests/other.rs", "use std::fs;"),
        source("crates/testkit/src/tree.rs", "use std::fs;"),
        source("xtask/src/sources.rs", "use std::fs;"),
    ];
    assert_eq!(bans::faults(&sources, &ban), ["crates/one/src/other.rs:2: std::fs: use Files"]);
    assert!(BANS.iter().any(|ban| ban.pattern == "blake3" && ban.owners == ["crates/core/src/hash.rs"]));
    assert!(BANS.iter().all(|ban| ban.within.starts_with("crates/") && !ban.instead.is_empty()));
}

#[test]
fn a_public_name_nothing_uses_is_dead() {
    let sources = [
        source(
            "crates/one/src/lib.rs",
            "pub fn used() {}\npub const fn unused() {}\npub struct Kept;\n    pub fn method_unused(&self) {}\npub(crate) fn inner() {}\nfn private() {}\npub mod name;",
        ),
        source("crates/one/src/user.rs", "fn caller() { used(); let _ = Kept; }"),
        source("crates/one/tests/all.rs", "fn test() { unused(); helper(); }"),
        source(
            "crates/testkit/src/lib.rs",
            "pub fn helper() {}\npub fn idle() {}\npub enum Shape {}\npub trait Idle {}\npub type Alias = u8;\npub static ONE: u8 = 1;",
        ),
    ];
    let expected = [
        "crates/one/src/lib.rs:2: unused is public and unused: remove it or use it",
        "crates/one/src/lib.rs:4: method_unused is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:2: idle is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:3: Shape is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:4: Idle is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:5: Alias is public and unused: remove it or use it",
        "crates/testkit/src/lib.rs:6: ONE is public and unused: remove it or use it",
    ];
    assert_eq!(names::faults(&sources), expected);
}

#[test]
fn logic_written_twice_is_named_once_for_each_pair_of_files() {
    let body = |names: [&str; 3]| {
        let [total, item, limit] = names;
        format!(
            "fn summed(items: &[u64]) -> u64 {{\n    let mut {total} = 0;\n    for {item} in items {{\n        if *{item} > {limit} {{\n            {total} += {item} * 2;\n        }} else {{\n            {total} -= 1;\n        }}\n    }}\n    #[inline]\n    use std::fmt;\n    let checked = {total}.max(3);\n    checked + 1\n}}\n"
        )
    };
    let first = body(["total", "item", "LIMIT"]);
    let renamed = body(["sum", "value", "MOST"]);
    let repetitive = "    writer.number(one);\n".repeat(30);
    let sources = [
        source("crates/one/src/a.rs", &first),
        source("crates/one/src/b.rs", &format!("fn before() {{}}\n{renamed}{renamed}")),
        source("crates/one/src/c.rs", &repetitive),
        source("crates/one/tests/d.rs", &first),
        source("crates/two/src/e.rs", &format!("{first}\n\nfn between() {{ let kept = 1; }}\n{first}")),
    ];
    let advice = "move the shared logic into one function";
    let expected = [
        format!("crates/one/src/b.rs:2 repeats crates/one/src/a.rs:1: {advice}"),
        format!("crates/two/src/e.rs:1 repeats crates/one/src/a.rs:1: {advice}"),
    ];
    assert_eq!(duplicates::faults(&sources), expected);
    assert_eq!(duplicates::WINDOW, 8);
}

#[test]
fn a_comment_of_any_kind_is_named_and_text_that_looks_like_one_is_not() {
    let code = [
        "/// what a function does",
        "fn first() {",
        "    let address = \"https://example.org/a\"; // why",
        "    let quote = '\"'; let mark = '\\''; let life: &'static str = \"//\";",
        "    let raw = r#\"one \" // two",
        "    // still inside the raw text\"#;",
        "    let bytes = br\"// bytes\"; /* a block",
        "    that goes on */ let after = 1;",
        "}",
    ];
    let faults =
        comments::faults(&[source("crates/one/src/a.rs", &code.join("\n")), source("xtask/tests/b.rs", "//! inner")]);
    let named = |line: usize| format!("crates/one/src/a.rs:{line}: {}", comments::SAID);
    let expected = vec![named(1), named(3), named(7), named(8), format!("xtask/tests/b.rs:1: {}", comments::SAID)];
    assert_eq!(faults, expected);
}

#[test]
fn packed_parameters_text_errors_and_names_defined_twice_are_named() {
    let first = [
        "pub struct Held {}",
        "const IDLE: u64 = 5;",
        "type Pair = (u32, u32);",
        "fn joined((first, last): (u32, u32), held: &Held) -> Result<u32, String> {",
        "    let (one, other): (u32, u32) = (first, last);",
        "    let read: Result<Vec<String>, Failure> = Ok(Vec::new());",
        "}",
    ];
    let second = ["struct Held;", "    pub(crate) const IDLE: u64 = 9;", "    type Item = u32;", "const fn idle() {}"];
    let test = ["struct Held;", "fn packed((a, b): (u32, u32)) -> Result<(), String> {}"];
    let sources = [
        source("crates/one/src/a.rs", &first.join("\n")),
        source("crates/two/src/b.rs", &second.join("\n")),
        source("crates/two/tests/c.rs", &test.join("\n")),
    ];
    let twice = |at: &str, name: &str| format!("{at}: {name} is defined in crates/one/src/a.rs too: {}", idioms::TWICE);
    let expected = vec![
        format!("crates/one/src/a.rs:3: {}", idioms::TUPLE),
        format!("crates/one/src/a.rs:4: {}", idioms::PACKED),
        format!("crates/one/src/a.rs:4: {}", idioms::TEXT_ERROR),
        twice("crates/two/src/b.rs:1", "Held"),
        twice("crates/two/src/b.rs:2", "IDLE"),
    ];
    assert_eq!(idioms::faults(&sources), expected);
}

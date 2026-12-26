use xtask::allowed::{Allowed, GLOBALS};
use xtask::globals::{self, PROCESS_STATIC, STDIO_BELOW_EDGE, UNNEEDED_GLOBAL};

use crate::source;

const CODE: &str = "\
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};
static HELD: Mutex<u8> = Mutex::new(0);
static FLAG: AtomicBool = AtomicBool::new(false);
static SHARED: OnceLock<u8> = OnceLock::new();
static TABLE: [u8; 2] = [1, 2];
fn say() {
    let mut out = std::io::stdout().lock();
    out.write_all(b\"hi\");
}
fn report() {
    let mut err = std::io::stderr().lock();
    err.write_all(b\"no\");
}
";

#[test]
fn a_mutable_static_and_stdio_below_the_edge_are_named() {
    let path = "crates/one/src/a.rs";
    let sources = [
        source(path, CODE),
        source(
            "crates/testkit/src/runtime.rs",
            "use std::sync::OnceLock;\nstatic SHARED: OnceLock<u8> = OnceLock::new();\n",
        ),
        source(
            "xtask/src/tool.rs",
            "use std::sync::Mutex;\nstatic HELD: Mutex<u8> = Mutex::new(0);\nfn tell() { let _ = std::io::stderr(); }\n",
        ),
    ];
    let trees = xtask::syntax::parse(&sources);
    let at = |file: &str, line: usize, subject: &str, said: &str| format!("{file}:{line}: {subject}: {said}");
    let expected = [
        at(path, 3, "HELD: Mutex", PROCESS_STATIC),
        at(path, 4, "FLAG: AtomicBool", PROCESS_STATIC),
        at(path, 5, "SHARED: OnceLock", PROCESS_STATIC),
        at(path, 8, "say: stdout", STDIO_BELOW_EDGE),
        at(path, 12, "report: stderr", STDIO_BELOW_EDGE),
        at("crates/testkit/src/runtime.rs", 2, "SHARED: OnceLock", PROCESS_STATIC),
    ];
    assert_eq!(globals::faults(&trees.parsed, &[]), expected);
}

#[test]
fn a_listed_place_is_not_named_and_one_no_longer_needed_is_reported() {
    let path = "crates/one/src/a.rs";
    let sources = [source(path, CODE)];
    let allowed = [
        Allowed { place: "crates/one/src/a.rs SHARED", kind: "OnceLock", hash: "", reason: "a fictional shared value" },
        Allowed { place: "crates/one/src/a.rs say", kind: "stdout", hash: "", reason: "a fictional edge" },
        Allowed { place: "crates/one/src/a.rs GONE", kind: "Mutex", hash: "", reason: "a fictional stale entry" },
        Allowed { place: "crates/two/src/b.rs Missing", kind: "Mutex", hash: "", reason: "a fictional absent file" },
    ];
    let trees = xtask::syntax::parse(&sources);
    let at = |line: usize, subject: &str, said: &str| format!("{path}:{line}: {subject}: {said}");
    let expected = [
        at(3, "HELD: Mutex", PROCESS_STATIC),
        at(4, "FLAG: AtomicBool", PROCESS_STATIC),
        at(12, "report: stderr", STDIO_BELOW_EDGE),
        format!("crates/one/src/a.rs GONE Mutex {UNNEEDED_GLOBAL}"),
    ];
    assert_eq!(globals::faults(&trees.parsed, &allowed), expected);
}

#[test]
fn program_edges_hold_stdio_and_imports_and_macros_are_followed() {
    let sources = [
        source("crates/cli/src/words.rs", "fn say() { let mut err = std::io::stderr().lock(); }"),
        source("crates/convert/src/main.rs", "fn main() { let mut out = std::io::stdout().lock(); }"),
        source(
            "crates/infer/src/main.rs",
            "fn main() { let written = writeln!(std::io::stderr(), \"x\"); drop(written); }",
        ),
        source("crates/infer/src/program.rs", "use std::io;\nfn run() { let mut shown = io::stdout().lock(); }"),
        source(
            "crates/one/src/a.rs",
            "use std::io::stderr as complain;\nfn tell() {\n    complain().lock();\n    writeln!(std::io::stdout(), \"hi\");\n}\n",
        ),
    ];
    let trees = xtask::syntax::parse(&sources);
    let expected = [
        format!("crates/one/src/a.rs:1: stderr: {STDIO_BELOW_EDGE}"),
        format!("crates/one/src/a.rs:3: tell: stderr: {STDIO_BELOW_EDGE}"),
        format!("crates/one/src/a.rs:4: tell: stdout: {STDIO_BELOW_EDGE}"),
    ];
    assert_eq!(globals::faults(&trees.parsed, &[]), expected);
}

#[test]
fn every_global_exception_names_its_reason() {
    assert_eq!(GLOBALS.iter().filter(|entry| entry.reason.trim().is_empty()).count(), 0);
}

#[test]
fn a_static_whose_state_hides_behind_a_name_is_named() {
    let path = "crates/one/src/a.rs";
    let text = "use std::sync::Mutex as Guarded;
use crate::held::Registry;
type Shared = Guarded<u8>;
static ALIASED: Shared = Shared::new(0);
static HELD: Registry = Registry::new();
static CHOSEN: Choice = Choice::Idle;
static DEEP: [Option<Outer>; 1] = [None];
static PLAIN: Settings = Settings::new();
static RENAMED: Guarded<u8> = Guarded::new(0);";
    let held = "pub struct Outer(Registry);
pub struct Registry { rows: Mutex<u8> }
pub enum Choice { Idle, Busy(AtomicBool), Waiting { until: u8 } }
pub struct Settings { most: u8 }";
    let sources = [source(path, text), source("crates/one/src/held.rs", held)];
    let trees = xtask::syntax::parse(&sources);
    let kinds = [
        (4, "ALIASED", "Mutex"),
        (5, "HELD", "Mutex"),
        (6, "CHOSEN", "AtomicBool"),
        (7, "DEEP", "Mutex"),
        (9, "RENAMED", "Mutex"),
    ];
    let expected = kinds.map(|(line, name, kind)| format!("{path}:{line}: {name}: {kind}: {PROCESS_STATIC}"));
    assert_eq!(globals::faults(&trees.parsed, &[]), expected);
}

#[test]
fn every_kind_of_state_inside_a_static_is_known() {
    let kinds = [
        "Mutex",
        "RwLock",
        "Once",
        "OnceLock",
        "OnceCell",
        "LazyLock",
        "LazyCell",
        "Cell",
        "RefCell",
        "UnsafeCell",
        "SyncUnsafeCell",
        "AtomicU8",
    ];
    let named = |kind: &str| {
        let sources = [source("crates/one/src/a.rs", &format!("static HELD: {kind}<u8> = {kind}::new(0);"))];
        globals::faults(&xtask::syntax::parse(&sources).parsed, &[])
    };
    let expected = kinds.map(|kind| vec![format!("crates/one/src/a.rs:1: HELD: {kind}: {PROCESS_STATIC}")]);
    assert_eq!(kinds.map(named), expected);
}

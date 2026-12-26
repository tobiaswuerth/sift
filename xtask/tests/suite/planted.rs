use std::fs;
use std::path::Path;

use tempfile::tempdir;
use xtask::allowed::Allowed;
use xtask::excused::Excused;
use xtask::structure::{Lists, faults};

use crate::fixture::{Member, workspace};
use crate::lapses::{Written, written};
use crate::{Tested, UNLISTED, put};

const PLANTED: &[Written<'static>] = &[
    written("crates/core/src/broken.rs", "fn (broken) {}"),
    written("crates/core/src/marked.rs", "\u{feff}fn work() {}\n"),
    written("crates/core/src/io.rs", "use std::fs;\nfn work() {}\n"),
    written("crates/core/src/hidden.rs", "include!(\"elsewhere\");\n"),
    written("crates/core/src/globbed.rs", "use std::collections::*;\nfn work() {}\n"),
    written("crates/core/src/silenced.rs", "#[allow(dead_code)]\nfn work() {}\n"),
    written("crates/core/src/spare.rs", "pub fn idle() {}\n"),
    written("crates/core/src/said.rs", "// said\nfn work() {}\n"),
    written("crates/core/src/paired.rs", "fn work(pair: (u8, u8)) {}\n"),
    written("crates/core/src/loose.rs", "const TAKE: fn(u8) -> bool = |one| one > 1;\n"),
    written("crates/core/src/loops.rs", "use crate::ring;\nfn work() {}\n"),
    written("crates/core/src/ring.rs", "use crate::loops;\nfn work() {}\n"),
    written("crates/core/src/deep.rs", "mod only;\n"),
    written("crates/core/src/deep/only.rs", "fn work() {}\n"),
    written("crates/core/src/waits.rs", "fn work(from: From) {\n    from.recv();\n}\n"),
    written("crates/core/src/shared.rs", "static HELD: Mutex<u8> = Mutex::new(0);\n"),
    written("crates/core/src/grown.rs", "struct Engine {\n    kept: Vec<u8>,\n    turn: AtomicU64,\n}\n"),
    written("crates/core/src/picked.rs", "fn work(rows: Rows) {\n    rows.skip(1).take(1);\n}\n"),
    written("crates/core/tests/a.rs", "#[test]\nfn silent() {}\n"),
    written("crates/core/clippy.toml", ""),
    written("docs/README.md", "Read `crates/gone/src`.\n"),
    written("proof/expectations/core.txt", "0 tests/a.rs::gone\n"),
];
const MODULES: &[&str] = &[
    "long", "broken", "marked", "wide", "io", "hidden", "globbed", "silenced", "spare", "first", "second", "said",
    "paired", "branched", "loose", "loops", "ring", "deep", "waits", "shared", "grown", "picked",
];
const LOGIC: &str = "    let total = items.len();
    for item in items {
        total += item;
    }
    if total > most {
        return Err(total);
    }
    while total < least {
        total *= 2;
    }
";
const NAMED: &[&str] = &[
    "sift-core must not depend on sift-sched: ",
    "sift-core depends on mystery, which is not approved for it: ",
    "crates/core/Cargo.toml: badges: ",
    "crates/core/clippy.toml: a configuration beside the gate's own ",
    "crates/core/src/broken.rs:1: this is no Rust: ",
    "crates/core/src/long.rs has 401 lines, ",
    "crates/core/src/marked.rs begins with a byte-order mark: ",
    "crates/core: Wide has 11 methods, ",
    "crates/core/src/io.rs:1: std::fs: the core does no I/O: ",
    "crates/core/src/io.rs:1: std::fs: reach files through ",
    "crates/core/tests/b.rs:2: std::thread::sleep: ",
    "crates/core/src/hidden.rs:1: include!: ",
    "crates/core/src/globbed.rs:1: std::collections",
    "crates/core/tests/b.rs:4: APPDATA: ",
    "crates/core/tests/b.rs:5: a drive letter: ",
    "crates/core/src/silenced.rs:1: #[allow]: ",
    "crates/core/src/spare.rs:1: idle is public and unused: ",
    "crates/core/src/second.rs:2 repeats crates/core/src/first.rs:1: ",
    "crates/core/src/second.rs:2 second repeats crates/core/src/first.rs:1 first: ",
    "crates/core/src/said.rs:1: comments are not written here: ",
    "crates/core/src/paired.rs:1: a tuple in a signature, ",
    "crates/core/src/branched.rs:1: work has 11 paths, ",
    "crates/core/src/loose.rs:1: logic outside a function ",
    "crates/core/src/lib.rs: loops uses ring, which is declared after it: ",
    "crates/core/src/deep: a folder that holds one module ",
    "crates/core/src/waits.rs:2: work: recv: ",
    "crates/core/src/shared.rs:1: HELD: Mutex: ",
    "crates/core/src/grown.rs:2: Engine.kept: ",
    "xtask/src/allowed.rs: crates/core/src/gone.rs work ok speaks of a place that holds no code: ",
    "crates/core/src/picked.rs:2: one element picked by skip and take: ",
    "crates/core: no test `hostile_queries_are_parsed_or_refused` ",
    "crates/core: no test `hostile_filters_are_parsed_or_refused` ",
    "crates/core: no test `hostile_documents_are_cut_into_passages` ",
    "crates/core: no test `hostile_wire_bytes_are_read_or_refused` ",
    "crates/core has no recorded public interface: ",
    "docs/README.md:1: `crates/gone/src` names nothing ",
    "crates/core: tests/a.rs::gone: an expectation changed or went away: ",
    "crates/core has the test programs a, b: ",
    "crates/core/tests/a.rs:2: silent: a test that asserts nothing: ",
    "xtask/src/excused.rs: crates/core src/ring.rs gone names no function: ",
];

fn plant(root: &Path) -> std::io::Result<()> {
    for Written { path, text } in PLANTED {
        put(root, path, text)?;
    }
    let methods: Vec<String> = (0..11).map(|number| format!("    fn act{number}(&self) {{}}\n")).collect();
    put(root, "crates/core/src/long.rs", &"fn filler() {}\n".repeat(401))?;
    put(root, "crates/core/src/wide.rs", &format!("struct Wide;\nimpl Wide {{\n{}}}\n", methods.concat()))?;
    put(root, "crates/core/src/first.rs", &format!("fn first() {{\n{LOGIC}}}\n"))?;
    put(root, "crates/core/src/second.rs", &format!("struct Second;\nfn second() {{\n{LOGIC}}}\n"))?;
    let branches = "    if one {}\n".repeat(10);
    put(root, "crates/core/src/branched.rs", &format!("fn work(one: bool) {{\n{branches}}}\n"))?;
    let homes = "const HOME: &str = \"APPDATA\";\nconst DRIVE: &str = ";
    let reaching = format!("fn rest() {{\n    std::thread::sleep(span);\n}}\n{homes}\"{}:/fictional\";\n", 'q');
    put(root, "crates/core/tests/b.rs", &reaching)?;
    let modules: Vec<String> = MODULES.iter().map(|module| format!("mod {module};\n")).collect();
    put(root, "crates/core/src/lib.rs", &modules.concat())?;
    let manifest = fs::read_to_string(root.join("crates/core/Cargo.toml"))?;
    put(root, "crates/core/Cargo.toml", &format!("{manifest}\n[badges]\n"))
}

#[test]
fn every_line_of_the_structure_step_names_the_fault_planted_for_it_and_nothing_else_is_named() -> Tested {
    let folder = tempdir()?;
    let members = [
        Member { name: "sift-core", needs: &["mystery", "sift-sched"], borrows: &[] },
        Member { name: "sift-sched", needs: &[], borrows: &[] },
        Member { name: "mystery", needs: &[], borrows: &[] },
    ];
    workspace(folder.path(), &members)?;
    plant(folder.path())?;
    let hazards = [Allowed { place: "crates/core/src/gone.rs work", kind: "ok", hash: "0", reason: "fictional" }];
    let excused = [Excused {
        package: "crates/core",
        key: "src/ring.rs gone",
        hash: "0",
        mutant: "none",
        occurrence: 1,
        reason: "fictional",
    }];
    let told = faults(folder.path(), &Lists { hazards: &hazards, excused: &excused, ..UNLISTED });
    let named = |(place, fault): (usize, &String)| {
        let start = NAMED.get(place).filter(|start| fault.starts_with(**start));
        start.map_or_else(|| fault.clone(), |start| (*start).to_owned())
    };
    assert_eq!(told.iter().enumerate().map(named).collect::<Vec<_>>(), NAMED);
    Ok(())
}

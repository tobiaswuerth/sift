use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};
use tempfile::tempdir;
use xtask::attendance::attended;
use xtask::census::dependencies;
use xtask::commits::{Logs, read};
use xtask::coverage::{Lines, cut_short, fold};
use xtask::files::names;
use xtask::layers;
use xtask::ledger::{Column, waiting};
use xtask::notices::shipped;
use xtask::origins::fetching;
use xtask::seal::unsealed;
use xtask::times::slow;

use crate::hostile::drawn;
use crate::seeded::Seeded;
use crate::{Tested, put, source};

pub(crate) const ROUNDS: usize = 400;
const HASH: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210";
pub(crate) const SIGNS: &[&str] = &[
    " ",
    " ",
    "\n",
    "\n",
    "\t",
    "\"",
    "'",
    "\\",
    "/",
    "+",
    "-",
    "@@ -1 +1 @@",
    "diff --git a/one.md b/one.md",
    "+++ b/one.md",
    "--- a/one.md",
    "\\ No newline at end of file",
    "commit ab12",
    "#",
    "hidden",
    "name",
    "é",
    "\u{1}",
    "\u{1}ab12",
    "\u{202e}",
    "\u{feff}",
];

#[test]
fn hostile_ledgers_settle_only_what_they_name() -> Tested {
    let text = "fn one() {}\n";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let known = xtask::ledger::known(&trees.parsed);
    let one = known.first().ok_or("one function")?;
    let named = format!(" - {}", one.key);
    let pieces =
        [" ", "\n", "\n", "\r\n", "~", "-", "\t", "\u{feff}", "é", "\0", one.hash.as_str(), OTHER, &one.key, &named];
    let (folder, mut seeded) = (tempdir()?, Seeded::new(20_261_228));
    let mut settled = 0_u32;
    for _ in 0..ROUNDS {
        let whole = format!("{} - {}\n", one.hash, one.key);
        let start = seeded.picked(&["", "~", "~~", "x", whole.as_str()]);
        let ledger = format!("{}\n{start}{}{named}\n", drawn(&mut seeded, &pieces), one.hash);
        put(folder.path(), "proof/ledger/one.txt", &ledger)?;
        let rows: Vec<Vec<&str>> = ledger.lines().map(|line| line.splitn(3, ' ').collect()).collect();
        let told = waiting(folder.path(), &known, Column::Mutants);
        assert_eq!(told.is_err(), rows.iter().any(|row| row.len() < 3), "{ledger:?}");
        let last = rows.iter().rfind(|row| row.last() == Some(&one.key.as_str())).and_then(|row| row.first());
        let owed = told.is_ok_and(|waiting| waiting.is_empty());
        assert!(!owed || last == Some(&one.hash.as_str()), "{ledger:?}");
        settled = settled.saturating_add(u32::from(owed));
    }
    assert!(settled > 0);
    Ok(())
}

#[test]
fn hostile_seals_vouch_only_for_what_they_hold() {
    let mut seeded = Seeded::new(20_261_229);
    let now = BTreeMap::from([("deny.toml".to_owned(), HASH.to_owned())]);
    let pieces = [" ", " ", "\n", "\n", "\r\n", "\t", HASH, HASH, OTHER, "deny.toml", "deny.toml", "xtask/a.rs", "é"];
    let whole = format!("{HASH} deny.toml\n");
    let mut silent = 0_u32;
    for _ in 0..ROUNDS {
        let first = seeded.picked(&["", whole.as_str()]);
        let sealed = format!("{first}{}", drawn(&mut seeded, &pieces));
        let told = unsealed(&now, &sealed);
        let mut lines = sealed.lines().filter_map(|line| line.split_once(' '));
        let last = lines.rfind(|(hash, path)| *path == "deny.toml" && [HASH, OTHER].contains(hash));
        assert!(!told.is_empty() || last.is_some_and(|(hash, _)| hash == HASH), "{sealed:?}");
        silent = silent.saturating_add(u32::from(told.is_empty()));
    }
    assert!(silent > 0);
    assert_eq!(unsealed(&now, "").len(), 1);
}

#[test]
fn hostile_names_from_git_come_back_whole_or_are_refused() {
    let mut seeded = Seeded::new(20_261_230);
    for _ in 0..ROUNDS {
        let given: Vec<String> = (0..4).map(|_| drawn(&mut seeded, SIGNS)).filter(|name| !name.is_empty()).collect();
        let all = given.iter().flat_map(|name| [name.as_str(), "\0"]).collect::<String>();
        assert_eq!(names(&all).ok(), Some(given), "{all:?}");
        let lost = format!("{all}a{}b\0{all}", char::REPLACEMENT_CHARACTER);
        assert!(crate::failure(names(&lost)).starts_with(&format!("a{}b ", char::REPLACEMENT_CHARACTER)), "{lost:?}");
    }
}

struct Drawn {
    messages: String,
    patches: String,
    wanted: Vec<(String, BTreeMap<String, Vec<u8>>)>,
}

fn commits(seeded: &mut Seeded) -> Drawn {
    let mut commits = Drawn { messages: String::new(), patches: String::new(), wanted: Vec::new() };
    for hash in ["ab12", "cd34"] {
        let message = drawn(seeded, SIGNS);
        let heads = "\ntree 1\nauthor Ada <ada@example.org> 1 +0000\ncommitter Bo <bo@example.org> 2 +0000\n\n";
        commits.messages.extend([hash, heads, &message, "\0"]);
        commits.patches.extend(["\u{1}", hash, "\n\n"]);
        let mut added = BTreeMap::from([("its message".to_owned(), format!("{message}\n").into_bytes())]);
        for path in ["one.md", "two.md"] {
            let text = drawn(seeded, SIGNS);
            let heading = format!("diff --git a/{path} b/{path}\nindex 1..2 100644\n--- a/{path}\n+++ b/{path}\n");
            commits.patches.extend([heading.as_str(), "@@ -3 +3,9 @@ fn one()\n-+++ b/gone.md\n"]);
            commits.patches.extend(text.lines().flat_map(|line| ["+", line, "\n"]));
            let whole: String = text.lines().flat_map(|line| [line, "\n"]).collect();
            added.extend(Some((path.to_owned(), whole.into_bytes())).filter(|(_, whole)| !whole.is_empty()));
        }
        commits.wanted.push((hash.to_owned(), added));
    }
    commits
}

#[test]
fn hostile_commits_hide_nothing_they_add() {
    let mut seeded = Seeded::new(20_261_231);
    for _ in 0..ROUNDS {
        let Drawn { messages, patches, wanted } = commits(&mut seeded);
        let logs = Logs { stored: messages.as_bytes(), patches: patches.as_bytes(), names: b"" };
        let found: Vec<_> = read(&logs).into_iter().map(|commit| (commit.hash, commit.added)).collect();
        assert_eq!(found, wanted);
    }
}

#[test]
fn hostile_run_reports_lose_no_slow_test() {
    let mut seeded = Seeded::new(20_270_102);
    let pieces = [
        "<testcase ",
        "<testcase ",
        " name=\"a\"",
        " classname=\"b\"",
        " time=\"",
        "\"",
        "\"",
        " ",
        "1.5",
        "-1",
        "nan",
        "inf",
        "1e999",
        "1e300",
        "\n",
        "\n",
        "/>",
        ">",
        "é",
        "\0",
        "\n<testcase name=\"a\" classname=\"b\" time=\"1.5\"/>\n",
        "\n<testcase name=\"a\" classname=\"b\" time=\"soon\"/>\n",
    ];
    let slowest = "    <testcase name=\"waits\" classname=\"sift-one::suite\" timestamp=\"x\" time=\"9.000\">";
    let limit = Duration::from_secs(10);
    let mut told = 0_u32;
    for _ in 0..ROUNDS {
        let report = format!("{}\n{slowest}\n{}", drawn(&mut seeded, &pieces), drawn(&mut seeded, &pieces));
        let Some(named) = slow(&report, limit) else { continue };
        assert!(!report.contains("\n<testcase name=\"a\" classname=\"b\" time=\"soon\"/>\n"), "{report:?}");
        assert!(
            named.iter().any(|one| one.starts_with("sift-one::suite waits took 9.0 of its 10 seconds")),
            "{report:?}"
        );
        told = told.saturating_add(1);
    }
    assert!(told > 0);
}

#[derive(Clone, Copy)]
struct Told {
    line: &'static str,
    number: u64,
    ran: bool,
}

const TOLD: &[Told] = &[
    Told { line: "DA:3,1", number: 3, ran: true },
    Told { line: "DA:3,0", number: 3, ran: false },
    Told { line: "DA:4,0", number: 4, ran: false },
    Told { line: "DA:5,18446744073709551615", number: 5, ran: false },
    Told { line: "DA:6,9223372036854775807,x", number: 6, ran: true },
];
const UNTOLD: &[&str] = &["DA:7,-1", "DA:,1", "DA:3", "DA: 3,1", "da:3,1", "FNDA:1,one", "é\0", ""];
const OWN: &str = "SF:/work/crates/one/src/a.rs";
const PLACES: &[&str] = &[OWN, OWN, "SF:/elsewhere/a.rs", "SF:/work/crates/one/tests/a.rs", "SF:", "end_of_record"];

#[test]
fn hostile_line_reports_prove_only_what_ran() {
    let mut seeded = Seeded::new(20_270_103);
    for _ in 0..ROUNDS {
        let mut report = Vec::new();
        let mut wanted: BTreeMap<u64, bool> = BTreeMap::new();
        for _ in 0..4 {
            let place = seeded.picked(PLACES);
            let told: Vec<Told> = (0..4).filter_map(|_| TOLD.get(seeded.below(9))).copied().collect();
            report.extend([place, seeded.picked(UNTOLD)]);
            report.extend(told.iter().map(|one| one.line));
            for one in told.iter().filter(|_| place == OWN) {
                *wanted.entry(one.number).or_insert(false) |= one.ran;
            }
        }
        let mut lines = Lines::new();
        let entered = fold(&mut lines, &report.join("\n"), Path::new("/work"), &[]);
        assert_eq!(lines.remove("crates/one/src/a.rs").unwrap_or_default(), wanted, "{report:?}");
        assert_eq!((lines.is_empty(), entered.is_empty()), (true, !wanted.values().any(|ran| *ran)), "{report:?}");
    }
}

#[test]
fn hostile_symbols_name_only_tests_that_are_spelled_in_them() {
    let mut seeded = Seeded::new(20_270_104);
    let pieces =
        ["1", "3one", "3one", "s", "_", "s_", "s1a_", "0", "9", "é", "2é", "99999999999999999999", ",", "4_1ab"];
    let mut found = 0_usize;
    for _ in 0..ROUNDS {
        let tail = drawn(&mut seeded, &pieces);
        let report =
            |count: &str| format!("SF:/work/crates/one/tests/suite/main.rs\nFNDA:{count},_RNvCs9_5suite{tail}");
        let named = attended(&report("1"), Path::new("/work"));
        for name in &named {
            let spelled = name.strip_prefix("sift-one::suite ").unwrap_or("not the suite");
            assert!(spelled.split("::").all(|part| tail.contains(part)), "{tail:?} gives {name:?}");
        }
        assert_eq!(attended(&report("0"), Path::new("/work")), BTreeSet::new());
        found = found.saturating_add(named.len());
    }
    assert!(found > 0);
}

#[test]
fn hostile_warnings_of_the_profile_tool_name_every_profile_cut_short() {
    let mut seeded = Seeded::new(20_270_105);
    let pieces = ["warning: ", "error: ", ".profraw", ".profraw: ", ": ", "\n", "\n", " ", "one", "é", "\0", "\r\n"];
    for _ in 0..ROUNDS {
        let (before, after) = (drawn(&mut seeded, &pieces), drawn(&mut seeded, &pieces));
        let warned = format!("{before}\nwarning: /work/sift-one.profraw: truncated profile data\n{after}");
        let named = cut_short(&warned);
        assert!(named.contains(&"/work/sift-one.profraw".to_owned()), "{warned:?}");
        let foreign =
            named.iter().filter(|name| !name.ends_with(".profraw") || !warned.contains(&format!("warning: {name}: ")));
        assert_eq!(foreign.collect::<Vec<_>>(), Vec::<&String>::new(), "{warned:?}");
    }
}

fn metadata(seeded: &mut Seeded, depth: usize) -> Value {
    const KEYS: &[&str] = &[
        "packages",
        "packages",
        "resolve",
        "nodes",
        "workspace_members",
        "dependencies",
        "deps",
        "pkg",
        "dep_kinds",
        "kind",
        "id",
        "name",
        "version",
        "source",
        "manifest_path",
        "license_file",
        "features",
        "download-binaries",
        "targets",
    ];
    const WORDS: &[&str] =
        &["", "one", "ort", "ort-sys", "sift-one", "normal", "build", "/work/one/Cargo.toml", "..", "é\0"];
    match seeded.below(if depth == 0 { 4 } else { 9 }) {
        0 => Value::Null,
        1 => json!(seeded.below(9)),
        2 | 3 => json!(seeded.picked(WORDS)),
        4 | 5 => (0..seeded.below(4)).map(|_| metadata(seeded, depth.saturating_sub(1))).collect(),
        _ => {
            let entries = (0..seeded.below(6).saturating_add(2)).map(|_| {
                let key = seeded.picked(KEYS).to_owned();
                (key, metadata(seeded, depth.saturating_sub(1)))
            });
            Value::Object(entries.collect::<Map<String, Value>>())
        }
    }
}

#[test]
fn hostile_metadata_of_cargo_is_read_or_told() {
    let mut seeded = Seeded::new(20_270_106);
    let mut packages = 0_usize;
    for _ in 0..ROUNDS {
        let packed = metadata(&mut seeded, 5);
        let whole = json!({"packages": packed, "resolve": metadata(&mut seeded, 5), "workspace_members": ["one"]});
        for graph in [&whole, &packed] {
            let listed = graph.get("packages").and_then(Value::as_array).map_or(0, Vec::len);
            assert_eq!((layers::read(graph).len(), dependencies(graph).len()), (listed, listed), "{graph}");
            assert!(
                shipped(graph, &["sift-one"]).map_or_else(|faults| !faults.is_empty(), |parts| !parts.is_empty()),
                "{graph}"
            );
            assert!(listed > 0 || fetching(graph).is_empty(), "{graph}");
            packages = packages.saturating_add(listed);
        }
    }
    assert!(packages > 0);
}

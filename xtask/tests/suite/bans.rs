use xtask::bans::{self, Ban, Scope};

use crate::source;

const BAN: &[Ban] = &[Ban {
    pattern: "std::fs",
    within: "crates/",
    owners: &["crates/one/src/disk.rs", "crates/one/src/io/"],
    instead: "use Files",
}];

fn lines(faults: &[String]) -> Vec<&str> {
    faults.iter().map(String::as_str).collect()
}

#[test]
fn a_banned_text_is_named_with_what_to_use_instead_unless_its_owner_holds_it() {
    let sources = [
        source("crates/one/src/disk.rs", "use std::fs;"),
        source("crates/one/src/io/deep.rs", "use std::fs;"),
        source("crates/one/src/ion.rs", "fn one() {}\nuse std::fs::File;\nlet again = std::fs::read;"),
        source("crates/one/src/io.rs", "use std::fs;"),
        source("crates/one/tests/other.rs", "use std::fs;"),
        source("crates/testkit/src/tree.rs", "use std::fs;"),
        source("xtask/src/sources.rs", "use std::fs;"),
    ];
    let faults = bans::faults(&sources, BAN, Scope::Product);
    assert_eq!(
        lines(&faults),
        [
            "crates/one/src/ion.rs:2: std::fs: use Files",
            "crates/one/src/ion.rs:3: std::fs: use Files",
            "crates/one/src/io.rs:1: std::fs: use Files",
        ]
    );
}

#[test]
fn a_scope_picks_product_tests_or_everything() {
    let sources = [
        source("crates/one/src/a.rs", "use std::fs;"),
        source("crates/one/tests/b.rs", "use std::fs;"),
        source("crates/testkit/src/c.rs", "use std::fs;"),
    ];
    let instead = "use Files";
    let of = |path: &str| format!("{path}:1: std::fs: {instead}");
    assert_eq!(bans::faults(&sources, BAN, Scope::Product), [of("crates/one/src/a.rs")]);
    assert_eq!(bans::faults(&sources, BAN, Scope::Tests), [of("crates/one/tests/b.rs")]);
    assert_eq!(
        bans::faults(&sources, BAN, Scope::All),
        [of("crates/one/src/a.rs"), of("crates/one/tests/b.rs"), of("crates/testkit/src/c.rs")]
    );
}

#[test]
fn the_core_does_no_io_and_each_contained_library_has_its_one_owner() {
    let sources = [
        source("crates/core/src/a.rs", "use std::fs;\nlet at = std::time::SystemTime;"),
        source("crates/core/src/hash.rs", "use blake3::Hasher;"),
        source("crates/store/src/b.rs", "use blake3::Hasher;\nuse std::thread;"),
        source("crates/sched/src/pool.rs", "use std::thread;"),
        source("crates/cli/src/main.rs", "let home = std::env::var(\"X\");"),
        source("crates/serve/src/json/c.rs", "use serde_json::Value;"),
        source("crates/serve/src/d.rs", "use serde_json::Value;"),
    ];
    let faults = bans::faults(&sources, bans::BANS, Scope::Product);
    let core = "the core does no I/O: keep this in store or above";
    let contained = "this library is used only in the module that owns it";
    let expected = [
        format!("crates/core/src/a.rs:1: std::fs: {core}"),
        format!("crates/core/src/a.rs:2: SystemTime: {core}"),
        "crates/core/src/a.rs:1: std::fs: reach files through sift_store::Files or a Source".to_owned(),
        "crates/store/src/b.rs:2: std::thread: work runs as units on the pool".to_owned(),
        format!("crates/store/src/b.rs:1: blake3: {contained}"),
        format!("crates/serve/src/d.rs:1: serde_json: {contained}"),
    ];
    assert_eq!(faults, expected);
}

#[test]
fn a_test_may_not_sleep_read_the_clock_or_switch_itself_off() {
    let sleep = ["thread", "sleep"].join("::");
    let pattern = ["sleep", "("].concat();
    let instant = ["Instant", "now"].join("::");
    let ignore = ["#[", "ignore]"].concat();
    let sources = [
        source("crates/one/tests/a.rs", &format!("fn f() {{ {sleep}(1); }}\n{ignore}\nlet at = {instant}();")),
        source("xtask/tests/b.rs", &format!("{sleep}(2);")),
        source("crates/one/src/c.rs", &format!("{sleep}(3);")),
    ];
    let faults = bans::faults(&sources, bans::TEST_BANS, Scope::Tests);
    let waits = "a test waits on a fake clock, or through the test kit's waits with a deadline";
    let expected = [
        format!("crates/one/tests/a.rs:1: {pattern}: {waits}"),
        format!("crates/one/tests/a.rs:3: {instant}: {waits}"),
        format!("crates/one/tests/a.rs:2: {}: a test runs or is removed", ["#[", "ignore"].concat()),
        format!("xtask/tests/b.rs:1: {pattern}: {waits}"),
    ];
    assert_eq!(faults, expected);
}

#[test]
fn a_check_is_met_not_switched_off_and_one_unsafe_block_has_its_place() {
    let allow = ["#[", "allow(dead_code)]"].concat();
    let expect = ["#[", "expect(x)]"].concat();
    let unsafe_fn = ["un", "safe fn f() {}"].concat();
    let unsafe_block = ["un", "safe { go() }"].concat();
    let sources = [
        source("crates/one/src/a.rs", &format!("{allow}\n{unsafe_fn}")),
        source("crates/cli/src/start.rs", &format!("{unsafe_block}\n{expect}")),
        source("crates/one/src/b.rs", &format!("{expect}\nmod inner;")),
        source("xtask/src/c.rs", &unsafe_fn),
    ];
    let faults = bans::faults(&sources, bans::HATCHES, Scope::All);
    let hatch = "a check is met, not switched off: ask the owner where one is truly wrong";
    let expected = [
        format!("crates/one/src/a.rs:1: {}: {hatch}", ["#[", "allow"].concat()),
        "crates/one/src/a.rs:2: unsafe: the one unsafe block starts the engine on Windows: nothing else needs one"
            .to_owned(),
        format!("crates/one/src/b.rs:1: {}: {hatch}", ["#[", "expect"].concat()),
    ];
    assert_eq!(faults, expected);
}

#[test]
fn each_scope_reaches_the_code_it_names_and_the_test_kit_may_set_homes() {
    let text = "assert!(ready);\n#[test]\nlet at = \"APPDATA\";";
    let sources = [
        source("crates/one/src/a.rs", text),
        source("crates/testkit/src/homes.rs", text),
        source("crates/testkit/src/other.rs", text),
        source("crates/one/tests/suite/main.rs", text),
    ];
    let checked = "product code returns an error where a check fails; assertions live in tests";
    let product = bans::faults(&sources, bans::BANS, Scope::Product);
    assert_eq!(product, [format!("crates/one/src/a.rs:1: assert!(: {checked}")]);
    let lives = "a test lives under tests/";
    let code = bans::faults(&sources, bans::CODE_BANS, Scope::Code);
    let tested = ["crates/one/src/a.rs", "crates/testkit/src/homes.rs", "crates/testkit/src/other.rs"]
        .map(|path| format!("{path}:2: #[test]: {lives}"));
    assert_eq!(code, tested);
    let homed =
        "a test points a program at a home only through sift_testkit::homes, which keeps it in a temporary folder";
    let trials = bans::faults(&sources, bans::TRIAL_BANS, Scope::Trials);
    let reached = ["crates/testkit/src/other.rs", "crates/one/tests/suite/main.rs"]
        .map(|path| format!("{path}:3: APPDATA: {homed}"));
    assert_eq!(trials, reached);
}

#[test]
fn code_is_compiled_everywhere_or_on_one_named_platform() {
    let text = [
        "#[cfg(windows)]",
        "    #[cfg(not(windows))]",
        "#[cfg(unix)]",
        "#[cfg(not(unix))]",
        "#[cfg(feature = \"fast\")]",
        "#![cfg(any())]",
        "let shown = cfg!(test);",
    ];
    let sources = [source("crates/one/src/a.rs", &text.join("\n")), source("xtask/src/b.rs", "#[cfg(any())]")];
    let reason = "code is compiled on every platform, or on one named: windows, unix";
    let expected = [
        format!("crates/one/src/a.rs:5: #[cfg(feature = \"fast\")]: {reason}"),
        format!("crates/one/src/a.rs:6: #![cfg(any())]: {reason}"),
    ];
    assert_eq!(bans::conditions(&sources), expected);
    assert_eq!(bans::CONDITIONS.len(), 4);
}

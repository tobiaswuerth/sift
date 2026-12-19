use xtask::bans::{self, Ban, Scope};
use xtask::paths;

use crate::source;

const BAN: &[Ban] = &[Ban {
    pattern: "std::fs",
    within: "crates/",
    owners: &["crates/one/src/disk.rs", "crates/one/src/io/"],
    instead: "use Files",
}];

fn banned(sources: &[xtask::sources::Source], bans: &[Ban], scope: Scope) -> Vec<String> {
    let trees = xtask::syntax::parse(sources);
    paths::faults(&trees.parsed, bans, scope)
}

#[test]
fn a_banned_path_is_named_with_what_to_use_instead_unless_its_owner_holds_it() {
    let sources = [
        source("crates/one/src/disk.rs", "use std::fs;"),
        source("crates/one/src/io/deep.rs", "use std::fs;"),
        source("crates/one/src/ion.rs", "fn one() {}\nuse std::fs::File;\nconst AGAIN: u8 = std::fs::read;"),
        source("crates/one/src/io.rs", "use std::fs;"),
        source("crates/one/tests/other.rs", "use std::fs;"),
        source("crates/testkit/src/tree.rs", "use std::fs;"),
        source("xtask/src/sources.rs", "use std::fs;"),
    ];
    assert_eq!(
        banned(&sources, BAN, Scope::Product),
        [
            "crates/one/src/ion.rs:2: std::fs::File: use Files",
            "crates/one/src/ion.rs:3: std::fs::read: use Files",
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
    let of = |path: &str| format!("{path}:1: std::fs: use Files");
    assert_eq!(banned(&sources, BAN, Scope::Product), [of("crates/one/src/a.rs")]);
    assert_eq!(banned(&sources, BAN, Scope::Tests), [of("crates/one/tests/b.rs")]);
    assert_eq!(banned(&sources, BAN, Scope::Code), [of("crates/one/src/a.rs"), of("crates/testkit/src/c.rs")]);
    assert_eq!(banned(&sources, BAN, Scope::Trials), [of("crates/one/tests/b.rs"), of("crates/testkit/src/c.rs")]);
    assert_eq!(
        banned(&sources, BAN, Scope::All),
        [of("crates/one/src/a.rs"), of("crates/one/tests/b.rs"), of("crates/testkit/src/c.rs")]
    );
}

#[test]
fn a_renamed_or_grouped_import_is_followed_to_the_path_it_names() {
    let core = "use std::{env, fs as disk};\nfn read() { let _ = (env::var(\"A\"), disk::read(\"b\")); }\nfn shown() -> String { format!(\"{}\", ::std::env::args().count()) }";
    let sources = [source("crates/core/src/a.rs", core)];
    let no_io = "the core does no I/O: keep this in store or above";
    let edge = "the environment is read by the command line and passed in";
    let files = "reach files through sift_store::Files or a Source";
    let found = banned(&sources, bans::BANS, Scope::Product);
    let lines: Vec<String> = [
        ("1: std::env", edge),
        ("1: std::fs", files),
        ("2: std::env::var", edge),
        ("2: std::fs::read", files),
        ("3: std::env::args", edge),
    ]
    .iter()
    .flat_map(|(place, also)| {
        [format!("crates/core/src/a.rs:{place}: {no_io}"), format!("crates/core/src/a.rs:{place}: {also}")]
    })
    .collect();
    assert_eq!(found, lines);
}

#[test]
fn a_test_may_not_sleep_or_read_the_real_clock_under_any_name() {
    let text = "use std::thread::sleep as nap;\nuse std::time::{Instant as Clock, SystemTime};\nfn t() { nap(ONE); Clock::now(); SystemTime::UNIX_EPOCH.elapsed(); tokio::time::sleep(ONE); }";
    let sources = [source("crates/one/tests/suite/a.rs", text), source("crates/one/src/a.rs", "fn t() { nap(ONE); }")];
    let waits = "a test waits on a fake clock, or through the test kit's waits with a deadline";
    let expected: Vec<String> = [
        "1: std::thread::sleep",
        "2: std::time::Instant",
        "2: std::time::SystemTime",
        "3: std::thread::sleep",
        "3: std::time::Instant::now",
        "3: std::time::SystemTime::UNIX_EPOCH",
        "3: tokio::time::sleep",
    ]
    .iter()
    .map(|place| format!("crates/one/tests/suite/a.rs:{place}: {waits}"))
    .collect();
    assert_eq!(banned(&sources, bans::TEST_BANS, Scope::Tests), expected);
}

#[test]
fn the_core_does_no_io_and_each_contained_library_has_its_one_owner() {
    let sources = [
        source("crates/core/src/a.rs", "use std::fs;\nconst AT: u8 = core::time::SystemTime;"),
        source("crates/core/src/hash.rs", "use blake3::Hasher;"),
        source("crates/store/src/b.rs", "use blake3::Hasher;\nuse std::thread;\nfn f() { candle_nn::ops(); }"),
        source("crates/infer/src/ops.rs", "use candle_core::Tensor;"),
    ];
    let found = banned(&sources, bans::BANS, Scope::Product);
    let contained = "this library is used only in the module that owns it";
    assert_eq!(
        found,
        [
            "crates/core/src/a.rs:1: std::fs: the core does no I/O: keep this in store or above".to_owned(),
            "crates/core/src/a.rs:1: std::fs: reach files through sift_store::Files or a Source".to_owned(),
            "crates/core/src/a.rs:2: std::time::SystemTime: the core does no I/O: keep this in store or above"
                .to_owned(),
            format!("crates/store/src/b.rs:1: blake3::Hasher: {contained}"),
            "crates/store/src/b.rs:2: std::thread: work runs as units on the pool, and a wait rests on the clock"
                .to_owned(),
            format!("crates/store/src/b.rs:3: candle_nn::ops: {contained}"),
        ]
    );
}

#[test]
fn product_code_asserts_nothing_and_no_code_is_hidden_in_a_macro_or_an_included_file() {
    let text =
        "macro_rules! keep { () => {} }\nfn f() { assert!(ready); debug_assert_eq!(a, b); include!(\"hidden.txt\"); }";
    let sources = [source("crates/one/src/a.rs", text), source("xtask/src/b.rs", text)];
    let checked = "product code returns an error where a check fails; assertions live in tests";
    let hidden = "code is written out where it runs, not generated by a macro or included from a file";
    assert_eq!(
        banned(&sources, bans::BANS, Scope::Product),
        [
            format!("crates/one/src/a.rs:2: assert!: {checked}"),
            format!("crates/one/src/a.rs:2: debug_assert_eq!: {checked}")
        ]
    );
    let everywhere = banned(&sources, bans::EVERYWHERE, Scope::All);
    let expected: Vec<String> = ["crates/one/src/a.rs", "xtask/src/b.rs"]
        .iter()
        .flat_map(|path| [format!("{path}:1: macro_rules!: {hidden}"), format!("{path}:2: include!: {hidden}")])
        .collect();
    assert_eq!(everywhere, expected);
}

#[test]
fn text_in_a_string_is_no_path_and_trips_no_path_ban() {
    let text = "fn f() -> &'static str { \"std::fs and Instantly unsafe\" }";
    let sources = [source("crates/core/src/a.rs", text), source("crates/one/tests/suite/a.rs", text)];
    assert_eq!(banned(&sources, bans::BANS, Scope::Product), Vec::<String>::new());
    assert_eq!(banned(&sources, bans::TEST_BANS, Scope::Tests), Vec::<String>::new());
}

#[test]
fn a_test_sets_homes_only_through_the_test_kit_and_names_no_real_machine() {
    let text =
        "let at = \"APPDATA\";\nlet far = \"E:/data\";\nlet near = \"\\\\\\\\server\\\\share\";\nlet fine = \"e:\";";
    let sources = [
        source("crates/one/src/a.rs", text),
        source("crates/testkit/src/homes.rs", text),
        source("crates/testkit/src/other.rs", text),
        source("crates/one/tests/suite/main.rs", text),
    ];
    let homed =
        "a test points a program at a home only through sift_testkit::homes, which keeps it in a temporary folder";
    let reach = "a test reaches only temporary folders of its own and the fakes of the test kit";
    let trials = bans::faults(&sources, bans::TRIAL_BANS, Scope::Trials);
    let unc = |path: &str| format!("{path}:3: \"\\\\\\\\: {reach}");
    let mut expected = vec![unc("crates/testkit/src/homes.rs")];
    for path in ["crates/testkit/src/other.rs", "crates/one/tests/suite/main.rs"] {
        expected.extend([format!("{path}:1: APPDATA: {homed}"), unc(path)]);
    }
    assert_eq!(trials, expected);
    let driven: Vec<String> =
        ["crates/testkit/src/homes.rs", "crates/testkit/src/other.rs", "crates/one/tests/suite/main.rs"]
            .iter()
            .map(|path| format!("{path}:2: a drive letter: {reach}"))
            .collect();
    assert_eq!(bans::drives(&sources), driven);
}

use xtask::bans::{self, Ban, Scope};
use xtask::owners::{PATH_ASKERS, REAL_CLOCK_TESTS};
use xtask::paths;

use crate::{real_root, source};

const BAN: &[Ban] = &[Ban {
    pattern: "std::fs",
    within: "crates/",
    owners: &["crates/one/src/disk.rs", "crates/one/src/io/"],
    instead: "use Files",
}];

pub(super) fn banned(sources: &[xtask::sources::Source], bans: &[Ban], scope: Scope) -> Vec<String> {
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
fn a_banned_path_that_another_crate_or_test_file_hands_on_is_followed_to_where_it_comes_from() {
    let sources = [
        source("crates/store/src/disk.rs", "pub use std::fs as kept;"),
        source("crates/index/src/a.rs", "use sift_store::disk::kept;\nfn f() { kept::read(\"a\"); }"),
        source("crates/store/src/disk/child.rs", "fn f() { self::super::kept::read(\"a\"); }"),
        source(
            "crates/one/tests/suite/held.rs",
            "pub(crate) mod slow {\n    pub(crate) use std::thread::sleep as nap;\n}",
        ),
        source("crates/one/tests/suite/a.rs", "use crate::held;\nfn f() { held::slow::nap(ONE); }"),
        source("crates/two/tests/suite/a.rs", "use crate::held;\nfn f() { held::slow::nap(ONE); }"),
    ];
    let files = "reach files through sift_store::Files or a Source";
    assert_eq!(
        banned(&sources, bans::BANS, Scope::Product),
        [
            format!("crates/index/src/a.rs:1: std::fs: {files}"),
            format!("crates/index/src/a.rs:2: std::fs::read: {files}"),
            format!("crates/store/src/disk/child.rs:1: std::fs::read: {files}"),
        ]
    );
    let waits = "a test waits on a fake clock, or through the test kit's waits with a deadline";
    assert_eq!(
        banned(&sources, bans::TEST_BANS, Scope::Tests),
        [
            format!("crates/one/tests/suite/held.rs:2: std::thread::sleep: {waits}"),
            format!("crates/one/tests/suite/a.rs:2: std::thread::sleep: {waits}")
        ]
    );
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
        "3: std::time::SystemTime::elapsed",
        "3: std::time::SystemTime::UNIX_EPOCH",
        "3: tokio::time::sleep",
    ]
    .iter()
    .map(|place| format!("crates/one/tests/suite/a.rs:{place}: {waits}"))
    .collect();
    assert_eq!(banned(&sources, bans::TEST_BANS, Scope::Tests), expected);
}

#[test]
fn the_core_does_no_io_and_a_contained_library_is_used_by_its_owner_alone() {
    let sources = [
        source("crates/core/src/a.rs", "use std::fs;\nconst AT: u8 = core::time::SystemTime;"),
        source("crates/core/src/hash.rs", "use blake3::Hasher;"),
        source("crates/store/src/b.rs", "use blake3::Hasher;\nuse std::thread;\nfn f() {}"),
    ];
    let found = banned(&sources, bans::BANS, Scope::Product);
    let contained = "this library is used only in crates/core/src/hash.rs, so call what is offered there";
    let wall = "time comes from a sift_core::time::Clock, and the time of day from the calendar the engine is given";
    assert_eq!(
        found,
        [
            "crates/core/src/a.rs:1: std::fs: the core does no I/O: keep this in store or above".to_owned(),
            "crates/core/src/a.rs:1: std::fs: reach files through sift_store::Files or a Source".to_owned(),
            "crates/core/src/a.rs:2: std::time::SystemTime: the core does no I/O: keep this in store or above"
                .to_owned(),
            format!("crates/core/src/a.rs:2: std::time::SystemTime: {wall}"),
            format!("crates/store/src/b.rs:1: blake3::Hasher: {contained}"),
            "crates/store/src/b.rs:2: std::thread: work runs as units on the pool, and a wait rests on the clock"
                .to_owned(),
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

fn breach(ban: &Ban, scope: Scope) -> String {
    let package = match ban.within {
        "" | "crates/" => "crates/apart",
        within => within.trim_end_matches('/'),
    };
    let used = if ban.pattern.ends_with('!') { ban.pattern.to_owned() } else { format!("{}::part", ban.pattern) };
    let path = if scope == Scope::Tests { "tests/suite/plan.rs" } else { "src/plan.rs" };
    let sources = [source(&format!("{package}/{path}"), &format!("fn f() {{ {used}(); }}"))];
    let found = banned(&sources, std::slice::from_ref(ban), scope);
    let expected = format!("{package}/{path}:1: {used}: {}", ban.instead.replace("OWNERS", &ban.owners.join(", ")));
    if found == [expected] { String::new() } else { format!("{} in {}: {found:?}", ban.pattern, ban.within) }
}

#[test]
fn every_row_of_the_bans_refuses_a_use_of_what_it_names() {
    let mut unmatched = Vec::new();
    for (bans, scope) in [(bans::BANS, Scope::Product), (bans::TEST_BANS, Scope::Tests), (bans::EVERYWHERE, Scope::All)]
    {
        unmatched.extend(bans.iter().map(|ban| breach(ban, scope)).filter(|said| !said.is_empty()));
    }
    assert_eq!(unmatched, Vec::<String>::new());
}

#[test]
fn every_owner_of_a_row_is_product_code_that_is_there_and_may_use_what_the_row_names() {
    let mut refused = Vec::new();
    for ban in bans::BANS {
        for owner in ban.owners {
            let path = if owner.ends_with('/') { format!("{owner}src/plan.rs") } else { (*owner).to_owned() };
            let sources = [source(&path, &format!("fn f() {{ {}::part(); }}", ban.pattern))];
            let product = bans::scoped(&sources[0], Scope::Product) && real_root().join(owner).exists();
            if !product || !banned(&sources, std::slice::from_ref(ban), Scope::Product).is_empty() {
                refused.push(format!("{} {owner}", ban.pattern));
            }
        }
    }
    assert_eq!(refused, Vec::<String>::new());
}

#[test]
fn every_row_of_the_bans_names_its_path_from_the_crate_it_comes_from() -> crate::Tested {
    let lock = std::fs::read_to_string(real_root().join("Cargo.lock"))?.replace('-', "_");
    let known = |head: &str| head == "std" || lock.contains(&format!("name = \"{head}\""));
    let paths = bans::BANS.iter().chain(bans::TEST_BANS).filter(|ban| !ban.pattern.ends_with('!'));
    let strange = paths.filter(|ban| !known(ban.pattern.split("::").next().unwrap_or_default()));
    assert_eq!(strange.map(|ban| ban.pattern).collect::<Vec<_>>(), [""; 0]);
    Ok(())
}

#[test]
fn a_deadline_that_never_ends_is_named_where_a_collections_own_work_does_not_ask_for_it() {
    let text = "use sift_core::time::Deadline;\nfn f() -> Deadline { Deadline::never() }";
    let sources = [source("crates/index/src/collection.rs", text), source("crates/index/src/rows.rs", text)];
    let work = "only a collection's own work reads without a moment in time: take its working or bulk reads";
    assert_eq!(
        banned(&sources, bans::BANS, Scope::Product),
        [format!("crates/index/src/rows.rs:2: sift_core::time::Deadline::never: {work}")]
    );
}

#[test]
fn a_banned_macro_is_named_by_its_full_path_and_under_any_name() {
    let text = "use std::assert as sure;
use std::include as part;
std::include!(\"hidden.txt\");
fn f() {
    part!(\"hidden.txt\");
    sure!(ready);
    std::assert!(ready);
    core::debug_assert!(ready);
    std::assert_matches!(kept, Some(_));
    core::debug_assert_matches!(kept, Some(_));
    format!(\"{}\", { std::assert_eq!(one, two); 1 });
}
std::cfg_select! { debug_assertions => { fn g() {} } _ => {} }
std::thread_local! { static HELD: Cell<u8> = const { Cell::new(1) }; }
fn h() { format!(\"{}\", { part!(\"hidden.txt\"); if one != (two) { !(three) } else { include } }); }";
    let path = "crates/one/src/a.rs";
    let sources = [source(path, text)];
    let checked = "product code returns an error where a check fails; assertions live in tests";
    let asserted: Vec<String> = [
        "6: std::assert!",
        "7: std::assert!",
        "8: std::debug_assert!",
        "9: std::assert_matches!",
        "10: std::debug_assert_matches!",
        "11: std::assert_eq!",
    ]
    .iter()
    .map(|place| format!("{path}:{place}: {checked}"))
    .collect();
    assert_eq!(banned(&sources, bans::BANS, Scope::Product), asserted);
    let hidden = "code is written out where it runs, not generated by a macro or included from a file";
    let chosen = "code is compiled on every platform, or on one named by a cfg attribute: windows, unix";
    let held = "what a thread keeps to itself is state that nothing shows: hold it in a value and pass it down";
    assert_eq!(
        banned(&sources, bans::EVERYWHERE, Scope::All),
        [
            format!("{path}:3: std::include!: {hidden}"),
            format!("{path}:5: std::include!: {hidden}"),
            format!("{path}:13: std::cfg_select!: {chosen}"),
            format!("{path}:14: std::thread_local!: {held}"),
            format!("{path}:15: std::include!: {hidden}"),
        ]
    );
}

#[test]
fn the_disk_is_asked_through_a_path_only_where_it_is_listed_and_in_the_core_nowhere() {
    let text = "use std::path::{Path, PathBuf};
fn f(path: &Path) -> bool {
    path.exists() || path.is_dir() || path.exists(1)
}
fn g(paths: &[PathBuf]) { paths.iter().filter(|path| PathBuf::is_file(path)).map(Path::read_dir); }
fn h() { std::os::unix::fs::symlink(one, two); std::time::UNIX_EPOCH.elapsed(); }";
    let sources = [source("crates/core/src/a.rs", text), source("crates/one/src/a.rs", text)];
    let no_io = "the core does no I/O: keep this in store or above";
    let files = "reach files through sift_store::Files or a Source";
    let asked = [
        "3: std::path::Path::exists",
        "3: std::path::Path::is_dir",
        "5: std::path::Path::is_file",
        "5: std::path::Path::read_dir",
        "6: std::os::unix::fs::symlink",
    ];
    let core =
        asked.iter().flat_map(|place| [no_io, files].map(|said| format!("crates/core/src/a.rs:{place}: {said}")));
    let wall = "time comes from a sift_core::time::Clock, and the time of day from the calendar the engine is given";
    let clock = [no_io, wall].map(|said| format!("crates/core/src/a.rs:6: std::time::SystemTime::elapsed: {said}"));
    let other = asked.iter().map(|place| format!("crates/one/src/a.rs:{place}: {files}"));
    let asking = std::iter::once(format!("crates/one/src/a.rs:6: std::time::SystemTime::elapsed: {wall}"));
    let expected: Vec<String> = core.chain(clock).chain(other).chain(asking).collect();
    assert_eq!(banned(&sources, bans::BANS, Scope::Product), expected);
}

#[test]
fn every_way_a_path_asks_the_disk_is_refused_as_a_call_and_as_a_name() {
    let ways = [
        "canonicalize",
        "exists",
        "is_dir",
        "is_file",
        "is_symlink",
        "metadata",
        "read_dir",
        "read_link",
        "symlink_metadata",
        "try_exists",
    ];
    for way in ways {
        let text = format!("fn f(path: &Path) {{ path.{way}(); }}\nfn g() {{ paths.map(std::path::Path::{way}); }}");
        let told = |path: &str| banned(&[source(path, &text)], bans::BANS, Scope::Product);
        let named = |line: u8| {
            format!(
                "crates/one/src/a.rs:{line}: std::path::Path::{way}: reach files through sift_store::Files or a Source"
            )
        };
        assert_eq!(told("crates/one/src/a.rs"), [named(1), named(2)]);
        assert_eq!(told("crates/store/src/disk.rs"), Vec::<String>::new(), "{way}");
    }
}

#[test]
fn every_library_of_the_product_has_its_owners() {
    let product = |user: &&str| user.starts_with("sift-") && *user != "sift-testkit";
    let used = xtask::approved::APPROVED.shipped.iter().filter(|approved| approved.users.iter().any(product));
    let owned = |name: &str| bans::BANS.iter().any(|ban| ban.pattern == name.replace('-', "_"));
    let free: Vec<&str> = used.map(|approved| approved.name).filter(|name| !owned(name)).collect();
    assert_eq!(free, [""; 0]);
}

#[test]
fn a_test_reads_the_systems_clock_only_where_it_is_listed() {
    let text = "use sift_store::clock::SystemClock as Real;\nfn t() { Real::default(); }";
    let sources = [source("crates/one/tests/suite/a.rs", text), source("crates/sched/tests/suite/pool.rs", text)];
    let waits = "a test waits on a fake clock, or through the test kit's waits with a deadline";
    let expected = ["1: sift_store::clock::SystemClock", "2: sift_store::clock::SystemClock::default"];
    assert_eq!(
        banned(&sources, bans::TEST_BANS, Scope::Tests),
        expected.map(|place| format!("crates/one/tests/suite/a.rs:{place}: {waits}"))
    );
}

#[test]
fn every_file_that_is_spared_a_ban_still_needs_it() -> crate::Tested {
    let lists = [
        (PATH_ASKERS, "std::path::Path::", bans::BANS, Scope::Product, "crates/one/src/a.rs"),
        (REAL_CLOCK_TESTS, "sift_store::clock::", bans::TEST_BANS, Scope::Tests, "crates/one/tests/suite/a.rs"),
    ];
    for (spared, beginning, bans, scope, elsewhere) in lists {
        let rows: Vec<Ban> = bans.iter().filter(|ban| ban.pattern.starts_with(beginning)).copied().collect();
        for path in spared {
            let text = std::fs::read_to_string(real_root().join(path))?;
            assert_ne!(banned(&[source(elsewhere, &text)], &rows, scope), Vec::<String>::new(), "{path}");
        }
    }
    Ok(())
}

#[test]
fn a_library_is_banned_once_in_each_place() {
    let mut rows: Vec<_> = xtask::bans::BANS.iter().map(|ban| (ban.pattern, ban.within)).collect();
    let all = rows.len();
    rows.sort_unstable();
    rows.dedup();
    assert_eq!(rows.len(), all);
}

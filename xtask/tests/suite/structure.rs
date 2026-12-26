use std::path::Path;

use tempfile::tempdir;
use xtask::allowed::Allowed;
use xtask::lapses::{GONE, LAPSED};
use xtask::ratchet;
use xtask::steps::Told;
use xtask::structure::{ALLOWLISTS, Lists, faults};

use crate::fixture::{Member, workspace};
use crate::{Tested, UNLISTED, failure, put};

fn structure(root: &Path) -> Vec<String> {
    faults(root, &UNLISTED)
}

#[test]
fn a_workspace_that_cannot_be_read_has_one_fault() {
    let missing = Path::new("no-such-workspace-for-the-gate");
    let why = failure(xtask::sources::read(missing));
    assert_eq!(structure(missing), [format!("the sources under no-such-workspace-for-the-gate cannot be read: {why}")]);
}

#[test]
fn a_folder_without_a_cargo_workspace_names_the_unreadable_metadata_and_goes_on() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "crates/one/src/lib.rs", "pub mod spare;\n")?;
    put(folder.path(), "crates/one/src/spare.rs", "pub fn idle() {}\n")?;
    put(folder.path(), "crates/one/notes.txt", "not a source")?;
    put(folder.path(), "xtask/src/lib.rs", "")?;
    let metadata =
        format!("cargo metadata could not be read: {}", failure(xtask::layers::packages("cargo", folder.path())));
    assert!(metadata.contains("cargo metadata failed: error: could not find `Cargo.toml`"));
    assert_eq!(
        structure(folder.path()),
        [
            metadata.as_str(),
            "crates/one/src/spare.rs:1: idle is public and unused: remove it or use it",
            "crates/one has no recorded public interface: the reviewer records it with `cargo xtask api`",
        ]
    );
    Ok(())
}

#[test]
fn a_clean_workspace_has_no_fault() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    let members = [
        Member { name: "sift-sched", needs: &[], borrows: &[] },
        Member { name: "sift-search", needs: &["sift-sched"], borrows: &["tempfile"] },
        Member { name: "tempfile", needs: &[], borrows: &[] },
    ];
    workspace(folder.path(), &members)?;
    put(folder.path(), "crates/sched/src/lib.rs", "mod work;\n")?;
    put(folder.path(), "crates/sched/src/work.rs", "fn work() {}\n")?;
    put(
        folder.path(),
        "crates/search/tests/suite/main.rs",
        "#[test]\nfn hostile_addresses_are_read_or_refused() { let mut drawn = Seeded::new(7); assert_eq!(drawn.bytes(1), drawn.bytes(1)); }\n",
    )?;
    assert_eq!(structure(folder.path()), Vec::<String>::new());
    Ok(())
}

#[test]
fn globals_and_stdio_below_the_edge_are_structure_faults() -> Tested {
    let folder = tempdir()?;
    let members = [Member { name: "sift-sched", needs: &[], borrows: &[] }];
    workspace(folder.path(), &members)?;
    put(folder.path(), "crates/sched/src/lib.rs", "mod held;\n")?;
    put(
        folder.path(),
        "crates/sched/src/held.rs",
        "use std::sync::Mutex;\nstatic HELD: Mutex<u8> = Mutex::new(0);\nfn tell() { let mut err = std::io::stderr().lock(); }\n",
    )?;
    let expected = [
        format!("crates/sched/src/held.rs:2: HELD: Mutex: {}", xtask::globals::PROCESS_STATIC),
        format!("crates/sched/src/held.rs:3: tell: stderr: {}", xtask::globals::STDIO_BELOW_EDGE),
    ];
    assert_eq!(structure(folder.path()), expected);
    Ok(())
}

#[test]
fn layers_and_the_approved_list_speak_for_the_packages_of_the_workspace() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    let members = [
        Member { name: "sift-sched", needs: &["sift-search"], borrows: &[] },
        Member { name: "sift-search", needs: &["mystery"], borrows: &["spare", "sift-cli"] },
        Member { name: "sift-cli", needs: &[], borrows: &[] },
        Member { name: "mystery", needs: &[], borrows: &[] },
        Member { name: "spare", needs: &[], borrows: &[] },
    ];
    workspace(folder.path(), &members)?;
    put(
        folder.path(),
        "crates/search/tests/suite/main.rs",
        "#[test]
fn hostile_addresses_are_read_or_refused() { let mut drawn = Seeded::new(7); assert_eq!(drawn.bytes(1), drawn.bytes(1)); }
",
    )?;
    let advice = "the owner approves a dependency, and the reviewer lists it in xtask/src/approved.rs";
    let mut faults = structure(folder.path());
    faults.sort();
    assert_eq!(
        faults,
        [
            "sift-sched must not depend on sift-search: a crate depends only on lower layers".to_owned(),
            format!("sift-search depends on mystery, which is not approved for it: {advice}"),
            format!("sift-search depends on spare, which is not approved for it: {advice}"),
            "sift-search must not test with sift-cli: a crate's tests use only lower layers and the test kit"
                .to_owned(),
        ]
    );
    Ok(())
}

#[test]
fn every_check_of_the_sources_reports_into_the_structure_in_its_order() -> Tested {
    let folder = tempdir()?;
    let members = [Member { name: "sift-core", needs: &[], borrows: &[] }];
    workspace(folder.path(), &members)?;
    let long = "fn filler() {}\n".repeat(401);
    put(folder.path(), "crates/core/src/long.rs", &long)?;
    put(folder.path(), "crates/core/src/broken.rs", "fn (broken) {}")?;
    put(folder.path(), "crates/core/src/io.rs", "use std::fs;\nfn work() {}\n")?;
    put(folder.path(), "crates/core/src/said.rs", "// said\nfn work() {}\n")?;
    put(folder.path(), "crates/core/src/loops.rs", "use crate::ring;\nfn work() {}\n")?;
    put(folder.path(), "crates/core/src/ring.rs", "use crate::loops;\nfn work() {}\n")?;
    put(folder.path(), "crates/core/src/lib.rs", "mod long;\nmod io;\nmod said;\nmod loops;\nmod ring;\n")?;
    put(folder.path(), "crates/core/tests/a.rs", "#[test]\nfn silent() {}\n")?;
    put(folder.path(), "crates/core/tests/b.rs", "")?;
    let hostile = |test: &str, reads: &str| {
        format!("crates/core: no test `hostile_{test}` feeds hostile input to {reads}: {}", xtask::surfaces::OWED)
    };
    let expected = [
        "crates/core/src/broken.rs:1: this is no Rust: expected identifier".to_owned(),
        "crates/core/src/long.rs has 401 lines, the most is 400: split the module".to_owned(),
        "crates/core/src/io.rs:1: std::fs: the core does no I/O: keep this in store or above".to_owned(),
        "crates/core/src/io.rs:1: std::fs: reach files through sift_store::Files or a Source".to_owned(),
        "crates/core/src/said.rs:1: comments are not written here: say it in a name, or in docs/".to_owned(),
        "crates/core/src/lib.rs: loops uses ring, which is declared after it: the `mod` lines run from the lowest module to the highest: declare it earlier, or move what is needed into a module declared before both".to_owned(),
        hostile("queries_are_parsed_or_refused", "the query language"),
        hostile("filters_are_parsed_or_refused", "`where` expressions"),
        hostile("documents_are_cut_into_passages", "markup and front matter"),
        hostile("wire_bytes_are_read_or_refused", "the wire codec"),
        "crates/core has the test programs a, b: keep one, tests/suite/main.rs, with the others as its modules".to_owned(),
        "crates/core/tests/a.rs:2: silent: a test that asserts nothing: assert what the scenario promises".to_owned(),
    ];
    assert_eq!(structure(folder.path()), expected);
    Ok(())
}

#[test]
fn golden_files_that_cannot_be_read_are_named() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "crates/one/src/lib.rs", "")?;
    put(folder.path(), "crates/one/tests/golden/inner/file.txt", "a golden file in a folder of its own")?;
    put(folder.path(), "xtask/src/lib.rs", "")?;
    let file = folder.path().join("crates/one/tests/golden/inner/file.txt");
    let lock = crate::unreadable(&file)?;
    let why = failure(std::fs::read(&file));
    let faults = structure(folder.path());
    assert_eq!(
        faults.iter().rfind(|fault| fault.starts_with("the golden files")),
        Some(&format!("the golden files cannot be read: {why}"))
    );
    assert_eq!(lock.held(), cfg!(windows));
    Ok(())
}

#[test]
fn a_listed_place_whose_code_changed_is_a_structure_fault_whichever_list_holds_it() -> Tested {
    let folder = tempdir()?;
    let members = [Member { name: "sift-sched", needs: &[], borrows: &[] }];
    workspace(folder.path(), &members)?;
    put(folder.path(), "crates/sched/src/lib.rs", "mod held;\n")?;
    put(
        folder.path(),
        "crates/sched/src/held.rs",
        "use std::sync::Mutex;\nstatic HELD: Mutex<u8> = Mutex::new(0);\nstruct Worker {\n    sent: Vec<u8>,\n    rows: Vec<u8>,\n}\nfn reap(child: Child) {\n    child.wait();\n}\n",
    )?;
    let listed = |place, kind| [Allowed { place, kind, hash: "stale", reason: "a fictional reason" }];
    let hazards = listed("crates/sched/src/held.rs reap", "wait");
    let globals = listed("crates/sched/src/held.rs HELD", "Mutex");
    let unbounded = listed("crates/sched/src/held.rs Worker", "sent");
    let sized = listed("crates/sched/src/held.rs Worker", "rows");
    let lists = Lists { hazards: &hazards, globals: &globals, unbounded: &unbounded, sized: &sized };
    let named = [
        ["allowed.rs", "reap wait"],
        ["allowed.rs", "HELD Mutex"],
        ["unbounded.rs", "Worker sent"],
        ["sized.rs", "Worker rows"],
    ]
    .map(|[list, place]| format!("xtask/src/{list}: crates/sched/src/held.rs {place} {LAPSED} "));
    let told = faults(folder.path(), &lists);
    assert_eq!(told.len(), named.len(), "{told:?}");
    let stale = told.iter().zip(&named).filter(|(fault, start)| !fault.starts_with(start.as_str()));
    assert_eq!(stale.collect::<Vec<_>>(), []);
    Ok(())
}

#[test]
fn the_gate_and_the_bar_hold_every_entry_of_the_lists_against_the_code() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "crates/fictional/src/lib.rs", "")?;
    put(folder.path(), "xtask/src/lib.rs", "")?;
    let lists = [
        ("allowed.rs", ALLOWLISTS.hazards),
        ("allowed.rs", ALLOWLISTS.globals),
        ("unbounded.rs", ALLOWLISTS.unbounded),
        ("sized.rs", ALLOWLISTS.sized),
    ];
    let mut wanted = Vec::new();
    assert_eq!(lists.map(|(_, entries)| entries.is_empty()), [false; 4]);
    for (list, entries) in lists {
        wanted.extend(entries.iter().map(|entry| format!("xtask/src/{list}: {} {} {GONE}", entry.place, entry.kind)));
    }
    let gone = |told: Vec<String>| -> Vec<String> { told.into_iter().filter(|fault| fault.ends_with(GONE)).collect() };
    assert_eq!(gone(Told::Structure.faults(folder.path())), wanted);
    assert_eq!(gone(ratchet::faults(folder.path(), &["xtask"])), wanted);
    Ok(())
}

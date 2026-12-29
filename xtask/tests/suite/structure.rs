use std::path::Path;

use tempfile::tempdir;
use xtask::allowed::Allowed;
use xtask::lapses::{GONE, LAPSED};
use xtask::ratchet;
use xtask::steps::Told;
use xtask::structure::{ALLOWLISTS, Lists, faults};

use crate::fixture::{Member, gate_tool, workspace};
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
    crate::fixture::settings(folder.path())?;
    put(folder.path(), "crates/one/src/lib.rs", "pub mod spare;\n")?;
    put(folder.path(), "crates/one/src/spare.rs", "pub fn idle() {}\n")?;
    put(folder.path(), "crates/one/notes.txt", "not a source")?;
    gate_tool(folder.path())?;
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

fn signed(root: &Path) -> Tested {
    let sources = xtask::sources::read(root)?;
    xtask::expectations::sign(root, &xtask::syntax::parse(&sources).parsed)?;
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
    signed(folder.path())?;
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
    signed(folder.path())?;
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
fn golden_files_that_cannot_be_read_are_named() -> Tested {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    put(folder.path(), "crates/one/src/lib.rs", "")?;
    put(folder.path(), "crates/one/tests/golden/inner/file.txt", "a golden file in a folder of its own")?;
    gate_tool(folder.path())?;
    let file = folder.path().join("crates/one/tests/golden/inner/file.txt");
    let lock = crate::unreadable(&file)?;
    let why = failure(std::fs::read(&file));
    let faults = structure(folder.path());
    assert_eq!(
        faults.iter().rfind(|fault| fault.starts_with("the records of the tests")),
        Some(&format!("the records of the tests cannot be judged: crates/one/tests/golden/inner/file.txt: {why}"))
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
        "use std::sync::Mutex;\nstatic HELD: Mutex<u8> = Mutex::new(0);\nstruct Worker {\n    sent: Vec<u8>,\n    said: Vec<u8>,\n    held: Vec<u8>,\n    late: Vec<u8>,\n    rows: Vec<u8>,\n    turn: Mutex<u8>,\n}\nfn reap(child: Child) {\n    child.wait();\n}\nfn bury(child: Child) {\n    child.wait();\n}\n",
    )?;
    let listed = |place, kind| [Allowed { place, kind, hash: "stale", reason: "a fictional reason" }];
    let hazards = listed("crates/sched/src/held.rs reap", "wait");
    let model_hazards = listed("crates/sched/src/held.rs bury", "wait");
    let globals = listed("crates/sched/src/held.rs HELD", "Mutex");
    let unbounded = listed("crates/sched/src/held.rs Worker", "sent");
    let talk_bounds = listed("crates/sched/src/held.rs Worker", "said");
    let model_bounds = listed("crates/sched/src/held.rs Worker", "held");
    let unbounded_above = listed("crates/sched/src/held.rs Worker", "late");
    let sized = listed("crates/sched/src/held.rs Worker", "rows");
    let lists = Lists {
        hazards: &hazards,
        model_hazards: &model_hazards,
        globals: &globals,
        unbounded: &unbounded,
        talk_bounds: &talk_bounds,
        model_bounds: &model_bounds,
        sync_bounds: &[],
        unbounded_above: &unbounded_above,
        sized: &sized,
        excused: &[],
    };
    let named = [
        ["allowed.rs", "reap wait"],
        ["allowed_models.rs", "bury wait"],
        ["allowed.rs", "HELD Mutex"],
        ["unbounded.rs", "Worker sent"],
        ["unbounded_talks.rs", "Worker said"],
        ["unbounded_models.rs", "Worker held"],
        ["unbounded_above.rs", "Worker late"],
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
        ("allowed_models.rs", ALLOWLISTS.model_hazards),
        ("allowed.rs", ALLOWLISTS.globals),
        ("unbounded.rs", ALLOWLISTS.unbounded),
        ("unbounded_talks.rs", ALLOWLISTS.talk_bounds),
        ("unbounded_models.rs", ALLOWLISTS.model_bounds),
        ("unbounded_sync.rs", ALLOWLISTS.sync_bounds),
        ("unbounded_above.rs", ALLOWLISTS.unbounded_above),
        ("sized.rs", ALLOWLISTS.sized),
    ];
    let mut wanted = Vec::new();
    assert_eq!(lists.map(|(_, entries)| entries.is_empty()), [false; 9]);
    for (list, entries) in lists {
        wanted.extend(entries.iter().map(|entry| format!("xtask/src/{list}: {} {} {GONE}", entry.place, entry.kind)));
    }
    let gone = |told: Vec<String>| -> Vec<String> { told.into_iter().filter(|fault| fault.ends_with(GONE)).collect() };
    assert_eq!(gone(Told::Structure.faults(folder.path())), wanted);
    assert_eq!(gone(ratchet::faults(folder.path(), &["xtask"])), wanted);
    Ok(())
}

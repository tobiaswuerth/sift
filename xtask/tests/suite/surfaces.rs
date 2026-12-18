use xtask::surfaces::{self, OWED, SURFACES, Surface};

use crate::source;

#[test]
fn a_registered_surface_owes_its_named_test_while_its_package_exists() {
    let registry = [
        Surface { package: "crates/one", test: "hostile_lines_are_refused", reads: "lines" },
        Surface { package: "crates/two", test: "hostile_frames_are_refused", reads: "frames" },
        Surface { package: "crates/gone", test: "hostile_bytes_are_refused", reads: "bytes" },
    ];
    let sources = [
        source("crates/one/src/lib.rs", "fn read() {}"),
        source("crates/one/tests/suite/main.rs", "#[test]\nfn hostile_lines_are_refused() { assert_eq!(1, 1); }"),
        source("crates/two/src/lib.rs", "fn read() {}"),
        source(
            "crates/two/tests/suite/main.rs",
            "fn hostile_frames_are_refused() {}\n#[test]\nfn other() { assert_eq!(1, 1); }",
        ),
        source("crates/three/tests/suite/main.rs", "#[test]\nfn hostile_frames_are_refused() { assert_eq!(1, 1); }"),
    ];
    let trees = xtask::syntax::parse(&sources);
    let owed = format!("crates/two: no test `hostile_frames_are_refused` feeds hostile input to frames: {OWED}");
    assert_eq!(surfaces::faults(&trees.parsed, &registry), [owed]);
    assert_eq!(SURFACES.len(), 13);
    assert!(SURFACES.iter().all(|surface| surface.test.starts_with("hostile_")));
}

use xtask::surfaces::{self, OWED, SURFACES, Surface};

use crate::source;

#[test]
fn a_registered_surface_owes_its_named_test_while_its_package_exists() {
    let registry = [
        Surface { package: "crates/one", test: "hostile_lines_are_refused", reads: "lines" },
        Surface { package: "crates/two", test: "hostile_frames_are_refused", reads: "frames" },
        Surface { package: "crates/gone", test: "hostile_bytes_are_refused", reads: "bytes" },
        Surface { package: "crates/four", test: "hostile_names_are_refused", reads: "names" },
        Surface { package: "crates/five", test: "hostile_words_are_refused", reads: "words" },
    ];
    let sources = [
        source("crates/one/src/lib.rs", "fn read() {}"),
        source(
            "crates/one/tests/suite/main.rs",
            "#[test]\nfn hostile_lines_are_refused() { let mut drawn = Seeded::new(7); assert_eq!(read(&drawn.bytes(9)), Ok(())); }",
        ),
        source("crates/four/src/lib.rs", "fn read() {}"),
        source(
            "crates/four/tests/suite/main.rs",
            "#[test]\nfn hostile_names_are_refused() { assert_eq!(read(b\"fixed\"), Ok(())); }",
        ),
        source("crates/five/src/lib.rs", "fn read() {}"),
        source(
            "crates/five/tests/suite/main.rs",
            "#[test]\nfn hostile_words_are_refused() { assert!(read(&sift_testkit::seeded::Seeded::new(3).words(4)).is_fine()); }",
        ),
        source("crates/two/src/lib.rs", "fn read() {}"),
        source(
            "crates/two/tests/suite/main.rs",
            "fn hostile_frames_are_refused() {}\n#[test]\nfn other() { assert_eq!(1, 1); }",
        ),
        source("crates/three/tests/suite/main.rs", "#[test]\nfn hostile_frames_are_refused() { assert_eq!(1, 1); }"),
    ];
    let trees = xtask::syntax::parse(&sources);
    let owed = [
        format!("crates/two: no test `hostile_frames_are_refused` feeds hostile input to frames: {OWED}"),
        format!("crates/four: no test `hostile_names_are_refused` feeds hostile input to names: {OWED}"),
    ];
    assert_eq!(surfaces::faults(&trees.parsed, &registry), owed);
    assert_eq!(SURFACES.len(), 41);
    assert!(SURFACES.iter().all(|surface| surface.test.starts_with("hostile_")));
}

#[test]
fn a_surface_test_counts_only_among_the_tests_of_its_own_package() {
    let registry = [Surface { package: "crates/six", test: "hostile_rows_are_refused", reads: "rows" }];
    let test = "#[test]\nfn hostile_rows_are_refused() { let mut drawn = Seeded::new(7); assert_eq!(read(&drawn.bytes(9)), Ok(())); }";
    let sources = [
        source("crates/six/src/lib.rs", test),
        source("crates/seven/tests/suite/main.rs", test),
        source("crates/sixty/tests/suite/main.rs", test),
    ];
    let trees = xtask::syntax::parse(&sources);
    let owed = format!("crates/six: no test `hostile_rows_are_refused` feeds hostile input to rows: {OWED}");
    assert_eq!(surfaces::faults(&trees.parsed, &registry), [owed]);
}

#[test]
fn every_surface_belongs_to_a_package_of_the_repository_and_each_is_named_once() {
    let gone = SURFACES.iter().filter(|surface| !crate::real_root().join(surface.package).join("src").is_dir());
    assert_eq!(gone.map(|surface| surface.package).collect::<Vec<_>>(), [""; 0]);
    let tests: std::collections::BTreeSet<&str> = SURFACES.iter().map(|surface| surface.test).collect();
    let read: std::collections::BTreeSet<&str> = SURFACES.iter().map(|surface| surface.reads).collect();
    assert_eq!([tests.len(), read.len()], [SURFACES.len(); 2]);
}

use xtask::sources::Source;
use xtask::{syntax, trials};

use crate::source;

fn faults_of(sources: &[Source]) -> Vec<String> {
    let trees = syntax::parse(sources);
    trials::faults(sources, &trees.parsed)
}

#[test]
fn a_test_that_asserts_nothing_is_named() {
    let code = "\
#[test]
fn silent() {
    let one = 1;
}
#[test]
fn says_it() {
    assert_eq!(1, 1);
}
#[test]
fn says_it_differently() {
    assert_ne!(1, 2);
}
#[test]
fn says_it_plainly() {
    assert!(true);
}
#[test]
fn says_it_with_a_path() {
    std::assert_eq!(1, 1);
}
#[test]
fn only_debugs() {
    debug_assert!(true);
}
fn helper() {}
";
    let sources = [source("crates/one/tests/suite/main.rs", code)];
    assert_eq!(
        faults_of(&sources),
        [
            format!("crates/one/tests/suite/main.rs:2: silent: {}", trials::SILENT),
            format!("crates/one/tests/suite/main.rs:22: only_debugs: {}", trials::SILENT),
        ]
    );
}

#[test]
fn an_assertion_that_holds_for_many_values_is_named_and_a_boolean_is_not() {
    let code = "\
#[test]
fn weak() {
    let x = Some(1);
    assert!(x.is_some());
    assert!(x.is_none(), \"with a message\");
    let ok: Result<u8, u8> = Ok(1);
    assert!(ok.is_ok());
    assert!(ok.is_err());
    assert!(!x.iter().is_empty());
    assert!(x.is_empty());
    assert!(x == Some(1));
    assert!(matches!(x, Some(_)));
    assert!(matches!(ok, Err(_)));
    assert!(matches!(x, Some(1)));
    assert!(Ok::<u8, u8>(1).is_ok());
    assert!(!x.is_empty_or(1));
    assert_eq!(x.is_some(), true);
}
";
    let sources = [source("xtask/tests/suite/main.rs", code)];
    let weak = |line| format!("xtask/tests/suite/main.rs:{line}: {}", trials::WEAK);
    assert_eq!(faults_of(&sources), [weak(4), weak(5), weak(7), weak(8), weak(9), weak(12), weak(13), weak(15)]);
}

#[test]
fn only_test_functions_in_test_files_are_checked_for_assertions() {
    let code = "#[test]\nfn silent() {}\n";
    let sources = [source("crates/one/src/a.rs", code), source("crates/one/tests/suite/main.rs", "fn helper() {}\n")];
    assert_eq!(faults_of(&sources), Vec::<String>::new());
}

#[test]
fn several_test_programs_in_one_package_are_named_and_one_suite_is_not() {
    let fine = "#[test]\nfn ok() { assert_eq!(1, 1); }\n";
    let sources = [
        source("crates/one/tests/a.rs", fine),
        source("crates/one/tests/b/main.rs", fine),
        source("crates/two/tests/suite/main.rs", fine),
        source("crates/two/tests/suite/more.rs", fine),
        source("crates/two/tests/suite/deeper/main.rs", fine),
        source("crates/three/tests/a.rs", fine),
        source("crates/three/tests/a.rs", fine),
        source("crates/three/src/lib.rs", "fn f() {}"),
    ];
    assert_eq!(
        faults_of(&sources),
        [
            "crates/one has the test programs a, b: keep one, tests/suite/main.rs, with the others as its modules",
            "crates/three has the test programs a: keep one, tests/suite/main.rs, with the others as its modules",
        ]
    );
}

#[test]
fn a_file_beside_the_suite_folder_is_a_program_a_product_folder_is_none_and_tests_need_one() {
    let sources = [
        source("crates/one/tests/suite.rs", "fn helper() {}"),
        source("crates/two/tests/suite/main.rs", "fn helper() {}"),
        source("crates/two/src/tests/plan.rs", "fn plan() {}"),
        source("crates/three/tests/suite/more.rs", "fn helper() {}"),
    ];
    assert_eq!(
        faults_of(&sources),
        [
            "crates/one has the test programs suite.rs: keep one, tests/suite/main.rs, with the others as its modules",
            "crates/three has tests and no program that runs them: declare them in tests/suite/main.rs",
        ]
    );
}

#[test]
fn programs_of_different_packages_are_counted_apart() {
    let fine = "#[test]\nfn ok() { assert_eq!(1, 1); }\n";
    let sources = [
        source("crates/one/tests/a.rs", fine),
        source("crates/two/tests/b.rs", fine),
        source("crates/two/tests/c/main.rs", fine),
        source("crates/two/tests/d/main.rs", fine),
    ];
    assert_eq!(
        faults_of(&sources),
        [
            "crates/one has the test programs a: keep one, tests/suite/main.rs, with the others as its modules",
            "crates/two has the test programs b, c, d: keep one, tests/suite/main.rs, with the others as its modules",
        ]
    );
}

#[test]
fn a_call_to_a_helper_named_assert_counts_as_an_assertion_only_when_the_helper_asserts() {
    let code = "#[test]\nfn by_function() { assert_round_trip(1); }\n#[test]\nfn by_method() { checker.assert_same(2); }\n#[test]\nfn by_path() { crate::kit::assert_close(3); }\n#[test]\nfn silent() { helper(); value.check(); (make)(1); }\n#[test]\nfn hollow() { assert_fine(&4); }\n#[test]\nfn unknown() { assert_elsewhere(5); }\nfn assert_round_trip(value: u8) { assert_eq!(value, value.clone()); }\nfn assert_fine<T>(_: &T) {}\nfn assert_chain(value: u8) { assert_round_trip(value); }\n";
    let kit = "pub fn assert_close(value: u8) { assert_chain_kit(value); }\npub fn assert_chain_kit(value: u8) { assert!(value < 9); }\npub struct Checker;\nimpl Checker {\n    pub fn assert_same(&self, value: u8) { assert_eq!(value, 2); }\n}\npub trait Checks {\n    fn assert_declared(&self);\n}";
    let sources = [source("crates/one/tests/suite/main.rs", code), source("crates/testkit/src/kit.rs", kit)];
    let silent = |line: usize, name: &str| format!("crates/one/tests/suite/main.rs:{line}: {name}: {}", trials::SILENT);
    assert_eq!(faults_of(&sources), [silent(8, "silent"), silent(10, "hollow"), silent(12, "unknown")]);
}

#[test]
fn a_matches_assertion_is_weak_when_its_pattern_admits_every_value_of_a_kind() {
    let code = "#[test]\nfn t() {\n    assert!(matches!(x, Ok(..)));\n    assert!(matches!(x, Ok(_) | Err(_)));\n    assert!(matches!(x, Some(_)));\n    assert!(matches!(x, None));\n    assert!(matches!(x, _));\n    assert!(matches!(x, Ok(1)));\n    assert!(matches!(x, Ok(_) if ready));\n    assert!(matches!(x, Kind::One));\n    assert!(matches!(x, Ok(_) | Err(Kind::Gone)));\n}\n";
    let path = "crates/one/tests/suite/main.rs";
    let weak: Vec<String> = [3, 4, 5, 6, 7].iter().map(|line| format!("{path}:{line}: {}", trials::WEAK)).collect();
    assert_eq!(faults_of(&[source(path, code)]), weak);
}

#[test]
fn a_weak_assertion_inside_a_helper_that_asserts_for_a_test_is_named_too() {
    let code = "fn assert_read(got: &Got) {\n    assert!(got.is_ok());\n}\nfn helper(got: &Got) {\n    \
                assert!(got.is_ok());\n}\n#[test]\nfn reads() {\n    assert_read(&read());\n}\n";
    let sources = [source("xtask/tests/suite/main.rs", code)];
    assert_eq!(faults_of(&sources), [format!("xtask/tests/suite/main.rs:2: {}", trials::WEAK)]);
}

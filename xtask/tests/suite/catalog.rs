use xtask::bounds::{self, UNBOUNDED_CHANNEL, UNBOUNDED_FIELD};

use crate::{parsed_faults, source};

const PATH: &str = "crates/one/src/a.rs";
const TESTS: &str = "crates/one/tests/suite/main.rs";
const WORKER: &str = "struct Worker { held: Vec<u8>, turn: Mutex<u8> }\n\
                      fn fits(worker: &Worker) -> bool { worker.held.len() <= LIMIT }\n";

fn told(files: &[(&str, &str)]) -> Vec<String> {
    let sources: Vec<_> = files.iter().map(|(path, text)| source(path, text)).collect();
    parsed_faults(&sources, |parsed| bounds::faults(parsed, &[]))
}

fn unbounded(line: usize) -> Vec<String> {
    vec![format!("{PATH}:{line}: Worker.held: {UNBOUNDED_FIELD}")]
}

fn judged(constant: &str, tests: &str) -> Vec<String> {
    told(&[(PATH, &format!("{constant}\n{WORKER}")), (TESTS, tests)])
}

#[test]
fn a_channel_made_inside_a_macro_call_is_named() {
    let code = "use std::sync::mpsc;\nfn start() { let held = vec![mpsc::channel::<u8>()]; }\n";
    assert_eq!(told(&[(PATH, code)]), [format!("{PATH}:2: start: channel: {UNBOUNDED_CHANNEL}")]);
}

#[test]
fn a_constant_that_is_no_integer_is_no_bound() {
    let tests = "#[test]\nfn t() { assert_eq!(LIMIT, 2); }\n";
    assert_eq!(judged("const LIMIT: usize = 2;", tests), Vec::<String>::new());
    assert_eq!(judged("const LIMIT: f64 = 2.0;", tests), unbounded(2));
}

#[test]
fn a_constant_is_asserted_only_where_a_test_function_asserts_and_by_any_form_of_it() {
    let constant = "const LIMIT: usize = 2;";
    let mentioned = "fn helper() { let spare = LIMIT; }\n";
    assert_eq!(judged(constant, mentioned), unbounded(2));
    for asserted in ["#[test]\nfn t() { assert!(LIMIT == 2); }\n", "#[test]\nfn t() { assert_bound(LIMIT); }\n"] {
        assert_eq!(judged(constant, asserted), Vec::<String>::new(), "{asserted}");
    }
}

#[test]
fn a_bound_is_a_constant_of_the_fields_own_crate() {
    let code = format!("const OTHER: usize = 2;\n{WORKER}");
    let elsewhere = ("crates/two/src/b.rs", "pub const LIMIT: usize = 2;\n");
    let tests = (TESTS, "#[test]\nfn t() { assert_eq!(LIMIT, 2); assert_eq!(OTHER, 2); }\n");
    assert_eq!(told(&[(PATH, &code), elsewhere, tests]), unbounded(2));
}

#[test]
fn only_the_product_code_of_the_crates_owes_a_bound_or_a_capacity() {
    let code = "struct Worker { held: Vec<u8>, turn: Mutex<u8> }\nfn start() { let held = channel(); }\n";
    let spared = ["xtask/src/a.rs", "crates/testkit/src/a.rs", TESTS];
    for path in spared {
        assert_eq!(told(&[(path, code)]), Vec::<String>::new(), "{path}");
    }
}

#[test]
fn a_name_that_any_number_of_files_import_plainly_stays_that_name() {
    let imports = "use crate::rows::Kept;\n".repeat(20_000);
    let code = format!("{imports}struct Worker {{ held: Kept, turn: Mutex<u8> }}\n");
    assert_eq!(told(&[(PATH, &code)]), Vec::<String>::new());
}

use xtask::complexity;

use crate::{parsed_faults, source};

fn faults_of(path: &str, text: &str) -> Vec<String> {
    parsed_faults(&[source(path, text)], complexity::faults)
}

fn ifs(count: usize) -> String {
    let branches = "    if flag { work(); }\n".repeat(count);
    format!("fn branchy(flag: bool) {{\n{branches}}}\n")
}

#[test]
fn ten_paths_a_function_are_fine_and_eleven_are_named() {
    assert_eq!(complexity::MOST_PATHS, 10);
    assert_eq!(faults_of("crates/one/src/a.rs", &ifs(9)), Vec::<String>::new());
    assert_eq!(
        faults_of("crates/one/src/a.rs", &ifs(10)),
        ["crates/one/src/a.rs:1: branchy has 11 paths, the most is 10: split it"]
    );
}

fn mixed(extra: usize) -> String {
    let more = "    if flag { work(); }\n".repeat(extra);
    format!(
        "fn mixed(flag: bool, items: &[u8]) {{
    if flag {{ work(); }}
    while flag {{ work(); }}
    for item in items {{ work(); }}
    match flag {{ true => 1, false => 2, _ => 3 }};
    let both = flag && flag;
    let either = flag || flag;
    let sum = 1 + 2;
    let same = sum == 3;
    let Some(first) = items.first() else {{ return; }};
    let closure = |value: bool| if value {{ 1 }} else {{ 2 }};
{more}}}
"
    )
}

#[test]
fn each_branch_loop_match_arm_logic_operator_and_let_else_counts_a_path() {
    assert_eq!(faults_of("crates/one/src/a.rs", &mixed(0)), Vec::<String>::new());
    assert_eq!(
        faults_of("crates/one/src/a.rs", &mixed(1)),
        ["crates/one/src/a.rs:1: mixed has 11 paths, the most is 10: split it"]
    );
}

#[test]
fn a_nested_function_counts_for_itself_and_not_for_the_one_around_it() {
    let inner = "    fn inner(flag: bool) {\n".to_owned() + &"        if flag { work(); }\n".repeat(10) + "    }\n";
    let code = format!("fn outer(flag: bool) {{\n    if flag {{ work(); }}\n{inner}}}\n");
    assert_eq!(
        faults_of("crates/one/src/a.rs", &code),
        ["crates/one/src/a.rs:3: inner has 11 paths, the most is 10: split it"]
    );
}

#[test]
fn a_method_is_named_with_its_owner_and_a_trait_function_without_a_body_is_skipped() {
    let branches = "        if flag { work(); }\n".repeat(10);
    let code = format!(
        "impl Held {{\n    fn run(&self, flag: bool) {{\n{branches}    }}\n}}\ntrait Walk {{\n    fn step(&self);\n}}\n"
    );
    assert_eq!(
        faults_of("crates/one/src/a.rs", &code),
        ["crates/one/src/a.rs:2: Held::run has 11 paths, the most is 10: split it"]
    );
}

#[test]
fn test_files_are_not_measured() {
    assert_eq!(faults_of("crates/one/tests/a.rs", &ifs(10)), Vec::<String>::new());
}

#[test]
fn a_guard_on_a_match_arm_is_one_more_path() {
    let arms = (0..6).map(|number| format!("        {number} if ready => {{}}\n")).collect::<Vec<_>>().concat();
    let code =
        format!("fn guarded(value: u8, ready: bool) {{\n    match value {{\n{arms}        _ => {{}}\n    }}\n}}\n");
    let faults = parsed_faults(&[source("crates/one/src/a.rs", &code)], xtask::complexity::faults);
    assert_eq!(faults, ["crates/one/src/a.rs:1: guarded has 13 paths, the most is 10: split it"]);
}

#[test]
fn the_paths_inside_a_macro_count() {
    let branches = "if a { b() } ".repeat(5);
    let guarded = "matches!(a, Some(one) if one > 1 && one < 9);";
    let faults = |more: &str| {
        let text = format!("fn f() {{ {branches} format!(\"{{}}\", {{ {branches} 1 }}); {more} }}");
        parsed_faults(&[source("crates/one/src/a.rs", &text)], xtask::complexity::faults)
    };
    assert_eq!(faults(""), ["crates/one/src/a.rs:1: f has 11 paths, the most is 10: split it"]);
    assert_eq!(faults(guarded), ["crates/one/src/a.rs:1: f has 12 paths, the most is 10: split it"]);
}

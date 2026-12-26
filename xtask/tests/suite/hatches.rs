use xtask::hatches::{self, CLOSED, CONCEALED, CONDITION, DOCUMENTED, EXTERN, HATCH, RAW, STACKED, TESTS_ONLY, UNSAFE};

use crate::{parsed_faults, source};

fn named(path: &str, found: &[(usize, &str, &str)]) -> Vec<String> {
    found.iter().map(|(line, what, said)| format!("{path}:{line}: {what}: {said}")).collect()
}

#[test]
fn only_the_attributes_that_switch_nothing_off_are_kept() {
    let text = [
        "#![allow(dead_code)]",
        "#[warn(clippy::unwrap_used)]",
        "#[deny(missing_docs)] #[forbid(x)]",
        "#[rustfmt :: skip]",
        "#[cfg_attr(windows, allow(x))]",
        "#[path = \"elsewhere.rs\"]",
        "#[ignore] #[should_panic] #[mutants::skip] #[tokio::test]",
        "#[doc = \"a comment in another form\"]",
        "/// a doc comment, named by the comment check",
        "#[derive(Debug, Clone)] #[must_use] #[inline] #[repr(C)] #[non_exhaustive]",
        "#[expect(unsafe_code)]",
        "struct Kept;",
    ]
    .join("\n");
    let path = "crates/one/src/a.rs";
    let expected = named(
        path,
        &[
            (1, "#[allow]", HATCH),
            (2, "#[warn]", HATCH),
            (3, "#[deny]", HATCH),
            (3, "#[forbid]", HATCH),
            (4, "#[rustfmt::skip]", HATCH),
            (5, "#[cfg_attr]", HATCH),
            (6, "#[path]", HATCH),
            (7, "#[ignore]", HATCH),
            (7, "#[should_panic]", HATCH),
            (7, "#[mutants::skip]", HATCH),
            (7, "#[tokio::test]", HATCH),
            (8, "#[doc]", DOCUMENTED),
            (11, "#[expect]", HATCH),
        ],
    );
    assert_eq!(parsed_faults(&[source(path, &text)], hatches::faults), expected);
}

#[test]
fn code_is_compiled_everywhere_or_on_one_named_platform() {
    let text = "#[cfg(windows)] fn a() {}\n#[cfg(not( unix ))] fn b() {}\n#[cfg(feature = \"fast\")] fn c() {}\n#[cfg] fn d() {}\nfn e() -> bool { cfg!(debug_assertions) || cfg!(unix) }";
    let path = "xtask/src/a.rs";
    let expected = named(path, &[(3, "#[cfg]", CONDITION), (4, "#[cfg]", CONDITION), (5, "cfg!", CONDITION)]);
    assert_eq!(parsed_faults(&[source(path, text)], hatches::faults), expected);
}

#[test]
fn a_test_lives_under_tests_and_one_unsafe_block_has_its_place() {
    let text = "#[test] fn t() {}\nunsafe fn f() {}\nfn g() { unsafe { go() } }\nunsafe impl Send for Kept {}\nunsafe trait Marked {}\nextern \"C\" { fn h(); }\nimpl Kept {}\ntrait Plain {}";
    let sources = [
        source("crates/one/src/a.rs", text),
        source("crates/one/tests/suite/a.rs", "#[test] fn t() {}"),
        source("crates/start/src/launch.rs", "#[expect(unsafe_code)]\nfn g() { unsafe { go() } }"),
    ];
    let expected = named(
        "crates/one/src/a.rs",
        &[
            (1, "#[test]", TESTS_ONLY),
            (2, "unsafe", UNSAFE),
            (3, "unsafe", UNSAFE),
            (4, "unsafe", UNSAFE),
            (5, "unsafe", UNSAFE),
            (6, "unsafe", UNSAFE),
        ],
    );
    assert_eq!(parsed_faults(&sources, hatches::faults), expected);
}

#[test]
fn a_function_under_two_conditions_is_named() {
    let text = "#[cfg(windows)]\n#[cfg(unix)]\nfn nowhere() {}\n#[cfg(unix)]\nfn somewhere() {}\nimpl Held {\n    #[cfg(windows)]\n    #[cfg(not(windows))]\n    fn never() {}\n}";
    let path = "crates/one/tests/suite/a.rs";
    let expected = named(path, &[(3, "nowhere", xtask::hatches::STACKED), (9, "Held::never", xtask::hatches::STACKED)]);
    assert_eq!(parsed_faults(&[source(path, text)], hatches::faults), expected);
}

#[test]
fn the_cfg_macro_is_held_to_the_platforms_like_the_attribute() {
    let path = "crates/one/src/a.rs";
    let text =
        "fn f() -> bool {\n    cfg!(windows) || cfg!(not(unix))\n}\nfn g() -> bool {\n    cfg!(feature = \"fast\")\n}";
    let sources = [source(path, text)];
    assert_eq!(parsed_faults(&sources, hatches::faults), named(path, &[(5, "cfg!", CONDITION)]));
}

#[test]
fn a_test_alone_may_ask_whether_the_mail_library_checks_what_it_reads() {
    let text = "fn f() -> bool {\n    cfg!(mail_parser_checked_str)\n}\nfn g() -> bool {\n    cfg!(mail_parser)\n}\n#[cfg(mail_parser_checked_str)]\nfn h() {}";
    let (product, suite) = ("crates/one/src/a.rs", "crates/one/tests/suite/a.rs");
    let other = [(5, "cfg!", CONDITION), (7, "#[cfg]", CONDITION)];
    let refused = [&[(2, "cfg!", CONDITION)], other.as_slice()].concat();
    assert_eq!(parsed_faults(&[source(product, text)], hatches::faults), named(product, &refused));
    assert_eq!(parsed_faults(&[source(suite, text)], hatches::faults), named(suite, &other));
}

#[test]
fn a_raw_name_and_an_extern_crate_line_hide_nothing() {
    let path = "crates/one/src/a.rs";
    let text = "extern crate serde_json as notes;
fn f(receiver: Receiver<u8>, r#type: u8) {
    std::r#fs::read(\"a\");
    receiver.r#recv();
    r#cfg!(windows);
    format!(\"{}\", receiver.r#ok());
    r#match(r#type);
}";
    let expected = named(
        path,
        &[(1, "extern crate", EXTERN), (3, "r#fs", RAW), (4, "r#recv", RAW), (5, "r#cfg", RAW), (6, "r#ok", RAW)],
    );
    assert_eq!(parsed_faults(&[source(path, text)], hatches::faults), expected);
}

#[test]
fn what_stands_in_a_macro_is_held_to_the_same_rules() {
    let path = "crates/one/src/a.rs";
    let text = "fn f(pointer: *const u8) {
    let bytes = vec![{
        #[expect(unsafe_code, reason = \"x\")]
        let read = unsafe { *pointer };
        read
    }];
    format!(\"{}\", { #[allow(clippy::unwrap_used)] let kept = bytes.first().unwrap(); kept });
    format!(\"{}\", vec![{ #[cfg(windows)] let one = 1; one }].len());
    ort::inputs![\"#[allow]\" => one, \"b\" => two];
    vec![{ fn hidden() {} hidden() }];
}";
    let expected = named(
        path,
        &[
            (3, "#[expect]", CONCEALED),
            (4, "unsafe", UNSAFE),
            (7, "#[allow]", CONCEALED),
            (8, "#[cfg]", CONCEALED),
            (10, "an item", CONCEALED),
        ],
    );
    assert_eq!(parsed_faults(&[source(path, text)], hatches::faults), expected);
}

#[test]
fn a_condition_is_held_to_the_platforms_under_any_name_and_inside_a_macro() {
    let path = "crates/one/src/a.rs";
    let text = "use std::cfg as asked;
fn f() -> bool {
    std::cfg!(debug_assertions) || asked!(feature = \"fast\") || core::cfg!(unix) || asked!(not(windows))
}
fn g() -> String {
    format!(\"{}{}\", cfg!(debug_assertions), std::cfg!(windows))
}";
    let expected = named(path, &[(3, "cfg!", CONDITION), (3, "cfg!", CONDITION), (6, "cfg!", CONDITION)]);
    assert_eq!(parsed_faults(&[source(path, text)], hatches::faults), expected);
}

#[test]
fn a_macro_whose_inside_cannot_be_read_is_named() {
    let path = "crates/one/src/a.rs";
    let text = "fn f() {
    vec![kept(1); 2];
    matches!(kept, Some(one) | Other { one } if one > 1);
    assert_matches!(kept, Some(1), \"said {}\", kept);
    json!({ \"a\": [1, { (key): null }, kept], \"b\": kept.len(), \"c\": -1 });
    serde_json::json!([]);
    json!(kept);
    ort::inputs![NAME => kept, OTHER => kept];
    write!(to, \"{one:>4}\", one = kept);
    tokio::select! { Some(one) = first.recv() => one, else => two }
    json!({ \"a\": let });
    Token![,];
}
macro_rules! made { ($one:expr) => { $one }; }";
    let expected = named(path, &[(10, "tokio::select!", CLOSED), (11, "json!", CLOSED)]);
    assert_eq!(parsed_faults(&[source(path, text)], hatches::faults), expected);
}

#[test]
fn a_condition_inside_another_compiles_nowhere_or_says_it_twice() {
    let text = "#[cfg(windows)]
mod held {
    #[cfg(unix)]
    fn never() {}
    #[cfg(windows)]
    impl Kept {
        fn twice(&self) {}
        #[cfg(unix)]
        fn neither(&self) {}
    }
    #[cfg(unix)]
    mod deep {}
    fn once() {}
}
#[cfg(unix)]
trait Marked {
    fn shown(&self);
}";
    let path = "crates/one/src/a.rs";
    let expected = named(
        path,
        &[(4, "never", STACKED), (6, "impl", STACKED), (9, "Kept::neither", STACKED), (12, "deep", STACKED)],
    );
    assert_eq!(parsed_faults(&[source(path, text)], hatches::faults), expected);
}

use xtask::shapes;

use crate::{parsed_faults, source};

fn faults_of(path: &str, text: &str) -> Vec<String> {
    parsed_faults(&[source(path, text)], shapes::faults)
}

fn at(path: &str, line: usize, said: &str) -> String {
    format!("{path}:{line}: {said}")
}

#[test]
fn a_tuple_in_a_signature_a_field_or_a_type_name_is_named() {
    let code = [
        "type Pair = (u32, u32);",
        "const BOTH: (u8, u8) = (1, 2);",
        "static ALL: [(u8, u8); 1] = [(1, 2)];",
        "struct Held {",
        "    pair: (u8, u8),",
        "    single: (u8,),",
        "    unit: (),",
        "}",
        "struct Plain(u8, u8);",
        "fn joined((first, last): (u32, u32), held: &Held) -> (u8, u8) {",
        "    let (one, other): (u32, u32) = (first, last);",
        "}",
        "impl Held {",
        "    fn nested(&self) -> Option<(u8, u8)> {}",
        "}",
        "impl Iterator for Held {",
        "    type Item = (u8, u8);",
        "}",
        "fn quiet(one: u8) -> () {}",
    ];
    let path = "crates/one/src/a.rs";
    let tuple = |line| at(path, line, shapes::TUPLE);
    let expected = [tuple(1), tuple(2), tuple(3), tuple(5), tuple(9), tuple(10), tuple(10), tuple(14), tuple(17)];
    assert_eq!(faults_of(path, &code.join("\n")), expected);
}

#[test]
fn an_error_returned_as_text_is_named_but_other_errors_and_results_are_not() {
    let code = [
        "fn a() -> Result<u32, String> {}",
        "fn b() -> Result<(), &'static str> {}",
        "fn c() -> std::result::Result<u8, String> {}",
        "fn d() -> Result<u8, Failure> {}",
        "fn e() -> Result<String, Failure> {}",
        "fn f() -> io::Result<u8> {}",
        "fn g() -> fmt::Result {}",
        "fn h() -> Result<u8, &String> {}",
        "fn i() -> Result<(u8, u8), String> {}",
        "fn j() -> Option<String> {}",
        "struct Held { read: Result<u8, String> }",
        "fn k() { let local: Result<u8, String> = Ok(1); }",
    ];
    let path = "crates/one/src/a.rs";
    let text = |line| at(path, line, shapes::TEXT_ERROR);
    let expected = [text(1), text(2), text(3), text(8), text(9), at(path, 9, shapes::TUPLE), text(11)];
    let mut faults = faults_of(path, &code.join("\n"));
    faults.sort();
    let mut wanted = expected.to_vec();
    wanted.sort();
    assert_eq!(faults, wanted);
}

#[test]
fn a_type_or_a_constant_defined_twice_is_named_within_one_top_folder() {
    let first = ["pub struct Held {}", "const IDLE: u64 = 5;", "type Alias = u8;", "const _: () = ();", "enum Kind {}"];
    let second = [
        "struct Held;",
        "    pub(crate) const IDLE: u64 = 9;",
        "trait Kind {}",
        "static IDLE: u8 = 1;",
        "const _: () = ();",
        "impl Held { const IDLE: u8 = 3; }",
        "const fn idle() {}",
    ];
    let third = ["enum Alias {}", "struct Held;", "const IDLE: u8 = 0;"];
    let sources = [
        source("crates/one/src/a.rs", &first.join("\n")),
        source("crates/two/src/b.rs", &second.join("\n")),
        source("crates/two/tests/c.rs", "struct Held;"),
        source("xtask/src/d.rs", &third.join("\n")),
    ];
    let twice =
        |at: &str, name: &str, before: &str| format!("{at}: {name} is defined in {before} too: {}", shapes::TWICE);
    let one = "crates/one/src/a.rs";
    let expected = [
        twice("crates/two/src/b.rs:1", "Held", one),
        twice("crates/two/src/b.rs:3", "Kind", one),
        twice("crates/two/src/b.rs:2", "IDLE", one),
        twice("crates/two/src/b.rs:4", "IDLE", one),
    ];
    assert_eq!(parsed_faults(&sources, shapes::faults), expected);
}

#[test]
fn a_type_alias_defined_twice_in_top_folders_is_named() {
    let sources =
        [source("crates/one/src/a.rs", "type Alias = u8;"), source("crates/one/src/b.rs", "type Alias = u16;")];
    let expected = [format!("crates/one/src/b.rs:1: Alias is defined in crates/one/src/a.rs too: {}", shapes::TWICE)];
    assert_eq!(parsed_faults(&sources, shapes::faults), expected);
}

#[test]
fn a_name_repeated_inside_one_file_or_inside_a_function_is_named() {
    let code = [
        "struct Held;",
        "fn body() {",
        "    struct Held;",
        "    const LIMIT: u8 = 1;",
        "    const LIMIT: u8 = 2;",
        "}",
    ];
    let path = "crates/one/src/a.rs";
    let twice = |line, name: &str| format!("{path}:{line}: {name} is defined in {path} too: {}", shapes::TWICE);
    assert_eq!(faults_of(path, &code.join("\n")), [twice(3, "Held"), twice(5, "LIMIT")]);
}

#[test]
fn a_function_that_only_acts_is_named_by_a_verb_not_a_participle() {
    let code = [
        "fn published() {}",
        "fn load_done() -> Result<(), Failure> {}",
        "fn closed() -> () {}",
        "fn kept() -> u32 { 1 }",
        "fn need() {}",
        "fn seed(self) {}",
        "fn read_closed() -> io::Result<()> {}",
        "fn left() -> Result<u8, Failure> {}",
        "fn closed_by() {}",
        "fn never() -> ! {}",
        "fn shown() -> fmt::Result {}",
        "struct Held;",
        "impl Held {",
        "    fn sealed(&self) {}",
        "}",
        "impl Display for Held {",
        "    fn shown(&self) {}",
        "}",
        "trait Walk {",
        "    fn stopped(&self);",
        "}",
        "fn outer() {",
        "    fn inner_written() {}",
        "}",
        "fn reseed() {}",
        "fn reopened() {}",
        "fn published_rows(&mut self) {}",
        "fn checked_width(width: u32) -> Result<(), Unfit> {}",
        "fn kept_rows() -> u32 { 1 }",
        "fn put_done_rows() {}",
        "fn seed_rows() {}",
    ];
    let path = "crates/one/src/a.rs";
    let misnamed = |line, name: &str| format!("{path}:{line}: {name}: {}", shapes::PARTICIPLE);
    let expected = [
        misnamed(1, "published"),
        misnamed(2, "load_done"),
        misnamed(3, "closed"),
        misnamed(7, "read_closed"),
        misnamed(9, "closed_by"),
        misnamed(11, "shown"),
        misnamed(14, "Held::sealed"),
        misnamed(20, "Walk::stopped"),
        misnamed(23, "inner_written"),
        misnamed(26, "reopened"),
        misnamed(27, "published_rows"),
        misnamed(28, "checked_width"),
    ];
    assert_eq!(faults_of(path, &code.join("\n")), expected);
}

#[test]
fn test_files_are_not_held_to_these_shapes() {
    let code = "struct Held;\nfn published() -> Result<(), String> { let _: (u8, u8); }\n";
    assert_eq!(faults_of("crates/one/tests/a.rs", code), Vec::<String>::new());
    assert_eq!(faults_of("crates/one/src/a.rs", ""), Vec::<String>::new());
}

#[test]
fn a_tuple_struct_or_variant_and_a_wrapped_or_aliased_text_error_are_named_but_what_a_trait_dictates_is_not() {
    let path = "crates/one/src/a.rs";
    let text = [
        "pub struct Pair(pub u8, pub u8);",
        "struct Id(u8);",
        "enum Shape { Both(u8, u8), One(u8), Named { a: u8, b: u8 } }",
        "type Problem = String;",
        "type Worse = Problem;",
        "fn a() -> Result<Pair, std::string::String> {}",
        "fn b() -> Result<u8, Box<str>> {}",
        "fn c() -> Result<u8, Worse> {}",
        "impl FromIterator<(u8, u8)> for Bag {",
        "    fn from_iter<I: IntoIterator<Item = (u8, u8)>>(items: I) -> Self {}",
        "}",
        "impl Iterator for Bag {",
        "    type Item = (u8, u8);",
        "}",
        "fn d() -> Result<u8, Box<Failure>> {}",
    ]
    .join("\n");
    let tuple = "a tuple in a signature, a field or a type name: make it a struct with named fields";
    let textual = "an error as text: return an error type, and make its text where it is shown";
    assert_eq!(
        faults_of(path, &text),
        [
            at(path, 1, tuple),
            at(path, 3, tuple),
            at(path, 6, textual),
            at(path, 7, textual),
            at(path, 8, textual),
            at(path, 13, tuple),
        ]
    );
}

#[test]
fn a_text_error_and_an_action_are_seen_under_another_name_of_the_result_and_in_a_helper() {
    let path = "crates/one/src/a.rs";
    let text = [
        "use std::result::Result as Outcome;",
        "use std::string::String as Words;",
        "fn a() -> Outcome<u8, String> {}",
        "fn b() -> Result<u8, Words> {}",
        "fn published() -> Outcome<(), Failure> {}",
        "impl Display for Held {",
        "    fn fmt(&self) -> (u8, u8) {",
        "        fn helper() -> Result<(u8, u8), String> {}",
        "    }",
        "}",
        "fn c() -> Outcome<Words, Failure> {}",
    ]
    .join("\n");
    let mut expected = [
        at(path, 3, shapes::TEXT_ERROR),
        at(path, 4, shapes::TEXT_ERROR),
        at(path, 8, shapes::TEXT_ERROR),
        at(path, 8, shapes::TUPLE),
        at(path, 5, &format!("published: {}", shapes::PARTICIPLE)),
    ];
    let mut found = faults_of(path, &text);
    found.sort();
    expected.sort();
    assert_eq!(found, expected);
}

#[test]
fn a_tuple_in_a_constant_of_a_type_and_in_the_default_of_a_parameter_is_named() {
    let path = "crates/one/src/a.rs";
    let text = [
        "impl Held {",
        "    const PAIR: (u8, u8) = (1, 2);",
        "    const ONE: u8 = 1;",
        "}",
        "trait Walk {",
        "    const PAIR: (u8, u8);",
        "}",
        "struct Wide<T = (u8, u8)>(T);",
        "struct Plain<T>(T);",
        "impl Walk for Held {",
        "    const PAIR: (u8, u8) = (1, 2);",
        "}",
    ]
    .join("\n");
    assert_eq!(faults_of(path, &text), [2, 6, 8, 11].map(|line| at(path, line, shapes::TUPLE)));
}

#[test]
fn an_error_of_any_kind_is_refused_in_the_product_but_where_the_text_is_made() {
    let text = [
        "use std::error::Error;",
        "fn a() -> Result<u8, Box<dyn Error>> {}",
        "type Loaded = Arc<dyn std::error::Error + Send + Sync>;",
        "struct Held { cause: Option<Box<dyn Send + Error>> }",
        "fn b(cause: &dyn Error) -> Box<dyn Shown> { Box::<dyn Error>::from(cause) }",
        "impl Error for Held { fn source(&self) -> Option<&(dyn Error + 'static)> {} }",
        "fn c() -> Box<Failure> {}",
    ]
    .join("\n");
    let path = "crates/one/src/a.rs";
    let refused = [2, 3, 4, 5].map(|line| at(path, line, shapes::ANY_ERROR));
    assert_eq!(faults_of(path, &text), refused);
    for spared in ["crates/cli/src/run.rs", "crates/testkit/src/kit.rs", "crates/one/tests/suite/a.rs"] {
        assert_eq!(faults_of(spared, &text), Vec::<String>::new(), "{spared}");
    }
}

#[test]
fn every_file_that_is_spared_an_error_of_any_kind_still_holds_one() -> crate::Tested {
    for path in xtask::owners::ANY_ERROR_ENDS {
        let text = std::fs::read_to_string(crate::real_root().join(path))?;
        let elsewhere = faults_of("crates/one/src/a.rs", &text);
        assert!(elsewhere.iter().any(|fault| fault.ends_with(shapes::ANY_ERROR)), "{path} needs its place no more");
    }
    Ok(())
}

#[test]
fn what_a_type_parameter_is_bound_to_is_read_like_the_rest_of_a_signature() {
    let path = "crates/one/src/a.rs";
    let code = "fn each<F: Fn((u8, u8)) -> Result<(), String>>(f: F) {}\nfn plain<T: Clone + Send>(one: T) {}\n";
    let found = parsed_faults(&[source(path, code)], shapes::faults);
    assert_eq!(found, [at(path, 1, shapes::TUPLE), at(path, 1, shapes::TEXT_ERROR)]);
}

#[test]
fn an_error_of_any_kind_is_known_under_another_name_and_behind_an_alias() {
    let text = [
        "use std::error::Error as StdError;",
        "type Any = dyn Error + Send;",
        "fn a() -> Result<u8, Box<dyn StdError>> { Ok(1) }",
        "fn b() -> Result<u8, Box<Any>> { Ok(1) }",
        "fn c() -> Result<u8, Box<dyn std::error::Error + Send + Sync>> { Ok(1) }",
        "fn d() -> Result<u8, Fault> { Ok(1) }",
        "fn e(cause: &dyn StdError) -> u8 { 1 }",
    ]
    .join("\n");
    let path = "crates/one/src/a.rs";
    assert_eq!(faults_of(path, &text), [3, 4, 5].map(|line| at(path, line, shapes::ANY_ERROR)));
}

#[test]
fn a_type_that_is_only_named_like_the_trait_is_no_error_of_any_kind() {
    let text = [
        "use std::io::Error;",
        "use crate::fault::Error as TlsError;",
        "fn a() -> Result<u8, Error> { Ok(1) }",
        "fn b() -> Result<u8, TlsError> { Ok(1) }",
        "fn c() -> Result<u8, Box<dyn std::error::Error>> { Ok(1) }",
        "type Other = Any;",
        "type Any = dyn std::error::Error;",
        "fn d() -> Result<u8, Box<Other>> { Ok(1) }",
    ]
    .join("\n");
    let path = "crates/one/src/a.rs";
    assert_eq!(faults_of(path, &text), [5, 8].map(|line| at(path, line, shapes::ANY_ERROR)));
}

#[test]
fn a_text_renamed_over_two_files_is_a_text_whichever_file_is_read_first() {
    let sources = [
        source("crates/one/src/a.rs", "use crate::b::Middle as Last;\nfn f() -> Result<u8, Last> {}"),
        source("crates/one/src/b.rs", "use std::string::String as Middle;"),
    ];
    let expected = [at("crates/one/src/a.rs", 2, shapes::TEXT_ERROR)];
    assert_eq!(parsed_faults(&sources, shapes::faults), expected);
}

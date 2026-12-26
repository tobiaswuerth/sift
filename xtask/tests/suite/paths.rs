use xtask::imports::Renames;
use xtask::macros::captured;
use xtask::paths::{self, GLOB};

use crate::{parsed_faults, source};

#[test]
fn a_glob_import_is_refused_wherever_it_stands() {
    let sources = [
        source("crates/one/src/a.rs", "use crate::*;\nuse std::{fmt, io::*};\nfn f() { use super::*; }"),
        source("xtask/tests/suite/b.rs", "use std::fmt;"),
    ];
    let expected: Vec<String> = ["1: crate*", "2: std::io*", "3: super*"]
        .iter()
        .map(|place| format!("crates/one/src/a.rs:{place}: {GLOB}"))
        .collect();
    assert_eq!(parsed_faults(&sources, paths::globs), expected);
}

#[test]
fn a_path_is_resolved_through_the_imports_of_its_file_and_core_reads_as_std() {
    let text = "use std::sync::mpsc::channel as chan;\nuse alloc::vec::{self as list};\nuse crate::later::{self};\nfn f() { chan::<u8>(); list::Vec::new(); later::last(); ::chan::x(); }";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let tree = trees.parsed.first().map(|tree| paths::references(tree, &Renames::default()));
    let shown: Vec<String> = tree
        .unwrap_or_default()
        .into_iter()
        .map(|reference| format!("{}:{}", reference.line, reference.path))
        .collect();
    assert_eq!(
        shown,
        [
            "1:std::sync::mpsc::channel",
            "2:std::vec",
            "3:crate::later",
            "4:std::sync::mpsc::channel",
            "4:u8",
            "4:std::vec::Vec::new",
            "4:crate::later::last",
            "4:chan::x",
        ]
    );
}

#[test]
fn the_arguments_of_a_macro_are_read_as_expressions_where_they_parse() {
    let text = "fn f() { format!(\"{}\", crate::later::last()); matches!(std::env::var(\"A\"), Ok(_)); matches!(crate::first::one(), Some(n) if n > 1); }";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let tree = trees.parsed.first().map(|tree| paths::references(tree, &Renames::default()));
    let shown: Vec<String> = tree.unwrap_or_default().into_iter().map(|reference| reference.path).collect();
    assert_eq!(
        shown,
        [
            "format!",
            "crate::later::last",
            "matches!",
            "std::env::var",
            "Ok",
            "matches!",
            "crate::first::one",
            "n",
            "Some"
        ]
    );
}

#[test]
fn a_format_string_captures_only_names_that_start_with_a_letter_or_underscore() {
    let open = '{';
    let text = format!("{open}0}} {open}{open}kept}}}} {open}_hidden:>4}} x{open}tail}} {open}}} {open}9lives}}");
    assert_eq!(captured(&text), ["_hidden", "tail"]);
}

#[test]
fn what_a_document_a_repeated_value_and_a_pair_hold_is_read_as_well() {
    let text = "fn f() {
    json!({ \"a\": [1, { \"b\": crate::one::held() }], (crate::two::key()): crate::three::VALUE });
    vec![crate::four::made(); crate::five::MOST];
    ort::inputs![crate::six::NAME => crate::seven::given()];
    assert_matches!(crate::eight::asked(), Some(crate::nine::KIND), \"{}\", crate::ten::told());
}";
    let sources = [source("crates/one/src/a.rs", text)];
    let trees = xtask::syntax::parse(&sources);
    let read = trees.parsed.first().map_or_else(Vec::new, |tree| paths::references(tree, &Renames::default()));
    let own = read.iter().filter_map(|reference| reference.path.strip_prefix("crate::"));
    let expected = [
        "one::held",
        "two::key",
        "three::VALUE",
        "four::made",
        "five::MOST",
        "six::NAME",
        "seven::given",
        "eight::asked",
        "ten::told",
        "nine::KIND",
    ];
    assert_eq!(own.collect::<Vec<_>>(), expected);
}

use xtask::blanks::packed;
use xtask::ledger::known;
use xtask::syntax;

use crate::lapses::{PATH, hash};
use crate::source;

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

fn alike(one: &str, other: &str) -> bool {
    packed(&lines(one)) == packed(&lines(other))
}

fn ledger(text: &str) -> Vec<String> {
    let sources = [source(PATH, text)];
    known(&syntax::parse(&sources).parsed).into_iter().map(|function| function.hash).collect()
}

#[test]
fn two_functions_that_differ_only_in_the_blanks_of_a_string_have_two_hashes() {
    let said = |text: &str| format!("fn say() -> &'static str {{\n    \"{text}\"\n}}\n");
    let hashes = [said("no model is set"), said("no modelis set"), said("nomodel is set")].map(|text| ledger(&text));
    assert_eq!(hashes.each_ref().map(Vec::len), [1; 3]);
    let [first, second, third] = hashes;
    assert_eq!([first == second, first == third, second == third], [false; 3]);
    assert_eq!(ledger(&said("no model is set").replace("    \"", "  \"")), first);
    let constant = "const SAID: &str = \"no model\";\n";
    assert_ne!(hash(constant, "SAID"), hash(&constant.replace("no model", "nomodel"), "SAID"));
}

#[test]
fn a_blank_counts_inside_every_kind_of_literal_and_nowhere_else() {
    let kinds = [
        ["\"a b\"", "\"ab\""],
        ["\"\\\" b\"", "\"\\\"b\""],
        ["\"\\\\\" ; \" b\"", "\"\\\\\" ; \"b\""],
        ["b\"a b\"", "b\"ab\""],
        ["return r\"a\\ b\"", "return r\"a\\b\""],
        ["r#\"a\" b\"#", "r#\"a\"b\"#"],
        ["br##\"a\"# b\"##", "br##\"a\"#b\"##"],
        ["cr\"a\tb\"", "cr\"ab\""],
        ["r\"a\nb\"", "r\"ab\""],
        ["\"a\nb\"", "\"ab\""],
        ["' '", "''"],
        ["['\"', ' ', '\"']", "['\"', '', '\"']"],
        ["'\\'' ; \"a b\"", "'\\'' ; \"ab\""],
        ["['\\'',' ']", "['\\'','']"],
    ];
    let merged: Vec<&str> = kinds.iter().filter(|[one, other]| alike(one, other)).map(|[one, _]| *one).collect();
    assert_eq!(merged, Vec::<&str>::new());
    let spaced = "fn  held < 'a >(one : &'a str,\n    other: r#type)  {\n  (one , 'b' )\n}";
    assert_eq!(packed(&lines(spaced)), "fnheld<'a>(one:&'astr,other:r#type){(one,'b')}");
}

#[test]
fn how_far_a_continued_string_is_indented_does_not_count() {
    let near = "say(\"the first \\\n  second\\\\\n x\")";
    let far = "say(\"the first \\\n\n        second\\\\\n x\")";
    assert_eq!(packed(&lines(near)), "say(\"the first second\\\\\n x\")");
    assert_eq!(packed(&lines(far)), packed(&lines(near)));
    assert_eq!(
        [alike(near, &near.replace("first \\", "first\\")), alike(near, &near.replace("\n x", "\nx"))],
        [false; 2]
    );
}

#[test]
fn a_continued_line_is_the_string_it_makes_and_no_other() {
    let continued = "say(\"one \\\n    next\")";
    assert!(alike(continued, "say(\"one next\")"));
    assert!(!alike(continued, "say(\"one \\next\")"));
    assert!(!alike(continued, "say(\"one\\next\")"));
}

#[test]
fn two_equal_marks_that_a_blank_keeps_apart_stay_apart() {
    for mark in ['&', '|', '<', '>', '=', ':', '.'] {
        let (apart, joined) = (format!("a {mark} {mark}b"), format!("a {mark}{mark} b"));
        assert_eq!(packed(&lines(&apart)), format!("a{mark} {mark}b"), "{mark}");
        assert_eq!(packed(&lines(&joined)), format!("a{mark}{mark}b"), "{mark}");
        assert!(alike(&apart, &format!("a  {mark}\n   {mark}  b")), "{mark}");
    }
    assert_eq!(packed(&lines("a = &b; c - -d; (e, f) ; g * *h")), "a=&b;c--d;(e,f);g**h");
    assert_eq!(packed(&lines("\"a\" & &b")), "\"a\"& &b");
    assert_eq!(packed(&lines("a & \"&\"")), "a&\"&\"");
}

#[test]
fn a_text_that_breaks_off_inside_a_literal_is_packed_to_its_end() {
    for open in ["say(\"a b", "r#\"a b", "'", "'\\", "\"a \\", ""] {
        assert_eq!(packed(&lines(open)), open.replace(' ', ""), "{open}");
    }
}

#[test]
fn after_a_continued_line_only_the_blanks_that_rust_drops_are_dropped() {
    let continued = |lead: &str| format!("fn say() -> &'static str {{\n    \"one \\\n{lead}two\"\n}}\n");
    let hashes = ["    ", "\t", "\u{a0}", "\u{a0}\u{a0}", "\u{2003}"].map(|lead| ledger(&continued(lead)));
    let [spaced, tabbed, unbroken, twice, wide] = hashes;
    assert_eq!(spaced.len(), 1);
    assert_eq!(spaced, tabbed);
    assert_eq!([&unbroken, &twice, &wide].map(|other| *other == spaced), [false; 3]);
    assert_eq!([unbroken == twice, unbroken == wide], [false; 2]);
}

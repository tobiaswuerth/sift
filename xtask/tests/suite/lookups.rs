use xtask::lookups::{self, LOOPED, PICKED};

use crate::{parsed_faults, source};

const CODE: &str = "fn writes(held: &mut Vec<u8>, kept: &mut Option<u8>, more: usize) {
    held.get_mut(0).into_iter().for_each(|first| *first = 1);
    held.first().iter().for_each(drop);
    kept.take().into_iter().for_each(drop);
    held.pop().iter_mut().for_each(|last| *last = 2);
    held.iter_mut().skip(2).take(1).for_each(|third| *third = 3);
    for second in held.iter().skip(1).take(1) {
        drop(second);
    }
    held.iter().for_each(drop);
    held.iter().skip(1).take(2).for_each(drop);
    held.iter().take(1).for_each(drop);
    held.iter().skip(1).take(more).for_each(drop);
    held.iter().take(more).into_iter().for_each(drop);
    held.get(0).into_iter().count();
    kept.take().map(drop);
    if let Some(first) = held.get_mut(0) {
        *first = 1;
    }
}
";

#[test]
fn a_lookup_turned_into_a_loop_and_one_element_picked_by_skip_and_take_are_named() {
    let found = parsed_faults(&[source("crates/one/src/a.rs", CODE)], lookups::faults);
    let named = |line: usize, said: &str| format!("crates/one/src/a.rs:{line}: {said}");
    assert_eq!(
        found,
        [named(2, LOOPED), named(3, LOOPED), named(4, LOOPED), named(5, LOOPED), named(6, PICKED), named(7, PICKED)]
    );
}

#[test]
fn tests_may_write_as_they_like() {
    let found = parsed_faults(&[source("crates/one/tests/suite/a.rs", CODE)], lookups::faults);
    assert_eq!(found, Vec::<String>::new());
}

#[test]
fn every_lookup_and_a_named_one_are_known_also_inside_a_macro() {
    let text = "const ONE: usize = 1;
const TWO: usize = 2;
fn f(rows: &Rows) {
    rows.iter().find(wanted).into_iter().for_each(drop);
    rows.iter().nth(3).into_iter().for_each(drop);
    rows.iter().next().into_iter().for_each(drop);
    rows.remove(key).into_iter().for_each(drop);
    rows.iter().position(wanted).iter().for_each(drop);
    vec!(rows.last().into_iter().for_each(drop));
    rows.first_mut().into_iter().for_each(drop);
    rows.last_mut().into_iter().for_each(drop);
    rows.iter().skip(4).take(ONE).count();
    rows.iter().skip(4).take(TWO).count();
}";
    let found = parsed_faults(&[source("crates/one/src/a.rs", text)], lookups::faults);
    let looped = (4..=11).map(|line: usize| format!("crates/one/src/a.rs:{line}: {LOOPED}"));
    let expected: Vec<String> = looped.chain([format!("crates/one/src/a.rs:12: {PICKED}")]).collect();
    assert_eq!(found, expected);
}

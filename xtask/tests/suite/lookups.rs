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

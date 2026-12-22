use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::help::{Alone, Helpers, Stint, Unfinished, shared};

type Valued = Box<dyn FnOnce() -> u64 + Send>;

fn jobs(count: u64, ran: &Arc<Mutex<Vec<u64>>>) -> Vec<Valued> {
    let made = (0..count).map(|number| -> Valued {
        let ran = Arc::clone(ran);
        Box::new(move || {
            locked(&ran).push(number);
            number.saturating_mul(10)
        })
    });
    made.collect()
}

struct Dropping;

impl Helpers for Dropping {
    fn hands(&self) -> usize {
        2
    }

    fn share(&self, mut stints: Vec<Stint>) -> Result<(), Unfinished> {
        drop(stints.pop());
        Alone.share(stints)
    }
}

struct Failing;

impl Helpers for Failing {
    fn hands(&self) -> usize {
        2
    }

    fn share(&self, stints: Vec<Stint>) -> Result<(), Unfinished> {
        drop(stints);
        Err(Unfinished { why: "the helpers went home".to_owned() })
    }
}

#[test]
fn work_shared_with_nobody_runs_in_order_and_gives_its_results_in_order() {
    let ran: Arc<Mutex<Vec<u64>>> = Arc::default();
    assert_eq!(shared(&Alone, jobs(5, &ran)), Ok(vec![0, 10, 20, 30, 40]));
    assert_eq!(*locked(&ran), [0, 1, 2, 3, 4]);
    assert_eq!(Alone.hands(), 1);
}

#[test]
fn no_work_shared_gives_no_results() {
    let none: Vec<Valued> = Vec::new();
    assert_eq!(shared(&Alone, none), Ok(Vec::new()));
}

#[test]
fn a_helper_that_drops_a_part_of_the_work_leaves_it_unfinished() {
    let ran: Arc<Mutex<Vec<u64>>> = Arc::default();
    let ended = shared(&Dropping, jobs(3, &ran));
    assert_eq!(ended, Err(Unfinished { why: "a helper dropped its part".to_owned() }));
    assert_eq!(*locked(&ran), [0, 1]);
    let shown = Unfinished { why: "a helper dropped its part".to_owned() }.to_string();
    assert_eq!(shown, "the shared work was not finished: a helper dropped its part");
}

#[test]
fn what_the_helpers_say_went_wrong_is_passed_on() {
    let ran: Arc<Mutex<Vec<u64>>> = Arc::default();
    assert_eq!(shared(&Failing, jobs(2, &ran)), Err(Unfinished { why: "the helpers went home".to_owned() }));
    assert_eq!(locked(&ran).len(), 0);
}

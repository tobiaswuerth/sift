use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use sift_core::held::{awaited, locked};

type Tested = Result<(), Box<dyn std::error::Error>>;

const MOST: Duration = Duration::from_secs(30);

#[test]
fn awaited_returns_at_once_when_nothing_is_pending() {
    let (state, signal) = (Mutex::new(false), Condvar::new());
    let guard = awaited(&signal, locked(&state), MOST, |pending| *pending);
    assert!(!*guard);
}

#[test]
fn awaited_returns_after_the_most_when_the_condition_never_clears() {
    let (state, signal) = (Mutex::new(true), Condvar::new());
    let guard = awaited(&signal, locked(&state), Duration::from_millis(5), |pending| *pending);
    assert!(*guard);
}

#[test]
fn awaited_returns_once_another_thread_clears_the_condition() -> Tested {
    let shared = Arc::new((Mutex::new(true), Condvar::new()));
    let other = Arc::clone(&shared);
    let guard = locked(&shared.0);
    let clearing = std::thread::spawn(move || {
        *locked(&other.0) = false;
        other.1.notify_all();
    });
    let guard = awaited(&shared.1, guard, MOST, |pending| *pending);
    assert!(!*guard);
    drop(guard);
    clearing.join().map_err(|panicked| format!("the clearing thread panicked: {panicked:?}"))?;
    Ok(())
}

#[test]
fn awaited_hands_back_a_state_whose_holder_panicked() {
    let shared = Arc::new((Mutex::new(true), Condvar::new()));
    let other = Arc::clone(&shared);
    let guard = locked(&shared.0);
    let failing = std::thread::spawn(move || {
        let mut held = locked(&other.0);
        *held = false;
        other.1.notify_all();
        std::panic::resume_unwind(Box::new("the holder failed"));
    });
    let guard = awaited(&shared.1, guard, MOST, |pending| *pending);
    assert!(!*guard);
    drop(guard);
    let payload = failing.join().err().and_then(|payload| payload.downcast_ref::<&str>().copied());
    assert_eq!(payload, Some("the holder failed"));
    assert!(shared.0.is_poisoned());
}

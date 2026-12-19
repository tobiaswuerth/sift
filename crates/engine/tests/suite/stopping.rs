use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::reply::Reply;

use crate::rig::{Rig, Tested};

#[test]
fn a_stop_call_is_answered_and_asks_the_engine_to_halt() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    assert!(!engine.halt().asked(Duration::ZERO));
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping);
    assert!(engine.halt().asked(Duration::ZERO));
    Ok(())
}

#[test]
fn a_wait_to_see_whether_a_halt_was_asked_answers_once_the_stop_comes() -> Tested {
    let rig = Rig::new()?;
    let engine = Arc::new(rig.engine()?);
    let waiting = Arc::clone(&engine);
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        if ready_tx.send(()).is_err() {
            return Err("the test stopped listening");
        }
        let asked = waiting.halt().asked(Duration::from_secs(30));
        done_tx.send(asked).map_err(|_error| "the test stopped listening")
    });
    ready_rx.recv()?;
    engine.call(&Call::Stop)?;
    assert!(done_rx.recv()?);
    waiter.join().map_err(|_error| "the helper thread panicked")??;
    Ok(())
}

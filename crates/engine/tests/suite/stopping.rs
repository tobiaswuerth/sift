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

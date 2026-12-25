use std::io::{self, Read};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_infer::tether::{CutOff, PARTING, Tethered, WayOut, attended};

use crate::Tested;
use crate::tether::{CUT, LEAST, Left, Open, Watched, caught, cut};

const ENDING: WayOut = WayOut { leave: |code| Err(io::Error::other(format!("asked for {code}"))), last: cut };
const BROKEN: &str = "the caller hung up in the middle of a message";

struct SlowToClose {
    clock: Arc<Watched>,
    span: Duration,
    input: Option<Tethered>,
}

impl Drop for SlowToClose {
    fn drop(&mut self) {
        drop(self.input.take());
        assert!(self.clock.turned(self.span));
    }
}

fn closing_for(span: Duration, input: impl Read + Send + 'static, served: io::Result<()>) -> Left<io::Result<()>> {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let load = move || Ok(SlowToClose { clock: watched, span, input: None });
    caught(ENDING, |cutting: CutOff<'_>| {
        attended(input, &clock, cutting, load, move |held, calls| {
            held.input = Some(calls);
            served
        })
    })
}

fn assert_left_closing(left: Left<io::Result<()>>, said: &str) {
    assert_eq!(left.outcome.err().as_deref(), Some(CUT));
    assert_eq!(left.log, format!("{said}\n"));
}

fn broken() -> io::Result<()> {
    Err(io::Error::other(BROKEN))
}

#[test]
fn a_model_that_closes_within_a_second_after_the_last_call_is_waited_for_and_the_outcome_handed_on() -> Tested {
    let closed = closing_for(PARTING.saturating_sub(LEAST), io::empty(), broken());
    let said = closed.outcome??.map_err(|error| error.to_string());
    assert_eq!((said, closed.log.as_str()), (Err(BROKEN.to_owned()), ""));
    Ok(())
}

#[test]
fn a_model_that_closes_slowly_after_the_last_call_is_left_and_nothing_is_said_of_it() {
    let quietly = "sift-model: it could not end itself and breaks off: asked for 0";
    assert_left_closing(closing_for(PARTING, io::empty(), Ok(())), quietly);
    assert_left_closing(closing_for(PARTING, Open, Ok(())), quietly);
}

#[test]
fn what_went_wrong_with_the_calls_is_still_said_where_the_model_closes_slowly() {
    let faulty = format!("sift-model: {BROKEN}\nsift-model: it could not end itself and breaks off: asked for 1");
    assert_left_closing(closing_for(PARTING, io::empty(), broken()), &faulty);
}

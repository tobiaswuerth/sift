use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_infer::tether::{LOADING, PARTING, Tethered, tethered};
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;

use crate::Tested;

const LONG: Duration = Duration::from_secs(8);
const LEAST: Duration = Duration::from_nanos(1);
const LOOKS: u64 = 2;

#[derive(Default)]
struct Watched {
    still: Still,
    looks: AtomicU64,
    looked: Latch,
}

impl Watched {
    fn turned(&self, span: Duration) -> bool {
        self.still.advance(span);
        !self.looked.closed_after(LONG)
    }
}

impl Clock for Watched {
    fn now(&self) -> Moment {
        let now = self.still.now();
        if now > Moment::default() && self.looks.fetch_add(1, Ordering::SeqCst) >= LOOKS {
            self.looked.release();
        }
        now
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
    }
}

fn held(work: impl FnOnce(Tethered<io::Empty>, &Watched) -> bool + Send + 'static) -> io::Result<bool> {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    tethered(io::empty(), &clock, move |input| work(input, &watched))
}

fn told<Outcome>(left: io::Result<Outcome>) -> Option<(io::ErrorKind, String)> {
    left.err().map(|error| (error.kind(), error.to_string()))
}

#[test]
fn a_load_has_the_engines_ten_minutes_and_a_call_ten_seconds_once_the_caller_is_gone() {
    assert_eq!((LOADING, PARTING), (Duration::from_mins(10), Duration::from_secs(10)));
}

#[test]
fn what_the_work_makes_of_its_input_is_handed_on() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let read = tethered(&b"three calls"[..], &clock, |mut input| {
        let mut text = String::new();
        input.read_to_string(&mut text).map(|_| text)
    })?;
    assert_eq!(read?, "three calls");
    Ok(())
}

#[test]
fn work_that_outlasts_its_input_is_waited_for_until_the_parting_is_over_and_left_then() -> Tested {
    let parted = |span: Duration| {
        held(move |input, clock| {
            drop(input);
            clock.turned(span)
        })
    };
    assert!(parted(PARTING.saturating_sub(LEAST))?, "work was left before its time");
    let said = "the caller is gone and the model did not come to an end within 10 s: the program ends without it";
    assert_eq!(told(parted(PARTING)), Some((io::ErrorKind::TimedOut, said.to_owned())));
    Ok(())
}

#[test]
fn work_that_does_not_come_to_its_input_is_waited_for_until_the_loading_is_over_and_left_then() -> Tested {
    let loading = |span: Duration| {
        held(move |input, clock| {
            let looked = clock.turned(span);
            drop(input);
            looked
        })
    };
    assert!(loading(LOADING.saturating_sub(LEAST))?, "work was left before its time");
    let said = "the model was not loaded within 10 min: the program ends without it";
    assert_eq!(told(loading(LOADING)), Some((io::ErrorKind::TimedOut, said.to_owned())));
    Ok(())
}

#[test]
fn work_whose_input_stays_open_is_never_hurried() -> Tested {
    let attended = held(|mut input, clock| {
        let read = input.read(&mut [0_u8; 8]).is_ok_and(|count| count == 0);
        clock.turned(LOADING.saturating_mul(100)) && read
    });
    assert!(attended?, "work was left while its caller waited");
    Ok(())
}

#[test]
fn work_that_breaks_off_is_an_error_and_not_waited_for() {
    let broken = held(|input, _clock| {
        drop(input);
        std::panic::resume_unwind(Box::new("broken in the test"));
    });
    let (kind, said) = told(broken).unwrap_or((io::ErrorKind::NotFound, String::new()));
    assert_eq!(kind, io::ErrorKind::Other);
    assert!(said.starts_with("the model's thread broke off: "), "{said}");
}

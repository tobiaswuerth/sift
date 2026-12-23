use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_infer::tether::{CutOff, LOADING, PARTING, Tethered, WayOut, tethered};
use sift_testkit::clock::Still;
use sift_testkit::latch::Latch;

use crate::Tested;

const LONG: Duration = Duration::from_secs(8);
pub(crate) const LEAST: Duration = Duration::from_nanos(1);
const LOOKS: u64 = 2;

#[derive(Default)]
pub(crate) struct Watched {
    pub(crate) still: Still,
    looks: AtomicU64,
    looked: Latch,
}

impl Watched {
    pub(crate) fn turned(&self, span: Duration) -> bool {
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

pub(crate) const CUT: &str = "cut";

pub(crate) const REFUSED: &str = "sift-model: it could not end itself and breaks off: refused\n";

pub(crate) const ENDING: WayOut = WayOut { leave: || Err(io::Error::other("refused")), last: cut };

fn cut() -> ! {
    std::panic::resume_unwind(Box::new(CUT))
}

struct Left<Outcome> {
    outcome: Result<io::Result<Outcome>, String>,
    log: String,
}

fn left<Input: Read + Send + 'static, Outcome: Send + 'static>(
    input: Input,
    clock: &Arc<dyn Clock>,
    work: impl FnOnce(Tethered<Input>) -> Outcome + Send + 'static,
) -> Left<Outcome> {
    let mut log = Vec::new();
    let cutting = CutOff { log: &mut log, ending: ENDING };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| tethered(input, clock, cutting, work)))
        .map_err(|how| how.downcast_ref::<&str>().copied().unwrap_or("another end").to_owned());
    Left { outcome, log: String::from_utf8_lossy(&log).into_owned() }
}

fn held(work: impl FnOnce(Tethered<io::Empty>, &Watched) -> bool + Send + 'static) -> Left<bool> {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    left(io::empty(), &clock, move |input| work(input, &watched))
}

fn assert_finished(left: &Left<bool>) {
    assert!(matches!(left.outcome, Ok(Ok(true))), "{:?}: {}", left.outcome, left.log);
    assert_eq!(left.log, "");
}

fn assert_cut(left: Left<bool>, said: &str) {
    assert_eq!(left.outcome.err().as_deref(), Some(CUT));
    assert_eq!(left.log, format!("sift-model: {said}: the program ends without it\n{REFUSED}"));
}

#[test]
fn a_load_has_the_engines_ten_minutes_and_a_call_three_seconds_once_the_caller_is_gone() {
    assert_eq!((LOADING, PARTING), (Duration::from_mins(10), Duration::from_secs(3)));
}

#[test]
fn what_the_work_makes_of_its_input_is_handed_on() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let read = left(&b"three calls"[..], &clock, |mut input| {
        let mut text = String::new();
        input.read_to_string(&mut text).map(|_| text)
    });
    assert_eq!(read.outcome???, "three calls");
    Ok(())
}

#[test]
fn work_that_outlasts_its_input_is_waited_for_until_the_parting_is_over_and_left_then() {
    let parted = |span: Duration| {
        held(move |input, clock| {
            drop(input);
            clock.turned(span)
        })
    };
    assert_finished(&parted(PARTING.saturating_sub(LEAST)));
    assert_cut(parted(PARTING), "the caller is gone and the model did not come to an end within 3 s");
}

#[test]
fn work_that_does_not_come_to_its_input_is_waited_for_until_the_loading_is_over_and_left_then() {
    let loading = |span: Duration| {
        held(move |input, clock| {
            let looked = clock.turned(span);
            drop(input);
            looked
        })
    };
    assert_finished(&loading(LOADING.saturating_sub(LEAST)));
    assert_cut(loading(LOADING), "the model was not loaded within 10 min");
}

#[test]
fn work_whose_input_stays_open_is_never_hurried() {
    let attended = held(|mut input, clock| {
        let read = input.read(&mut [0_u8; 8]).is_ok_and(|count| count == 0);
        clock.turned(LOADING.saturating_mul(100)) && read
    });
    assert_finished(&attended);
}

#[test]
fn work_that_breaks_off_is_an_error_and_not_waited_for() {
    let broken = held(|input, _clock| {
        drop(input);
        std::panic::resume_unwind(Box::new("broken in the test"));
    });
    let error = broken.outcome.map_or(None, Result::err);
    let (kind, said) = error.map(|error| (error.kind(), error.to_string())).unzip();
    assert_eq!(kind, Some(io::ErrorKind::Other));
    let said = said.unwrap_or_default();
    assert!(said.starts_with("the model's thread broke off: "), "{said}");
}

use std::io::{self, Read};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_infer::tether::{CutOff, PACKING, PARTING, STUCK_EXIT, Tethered, Vigil, WayOut, tethered};
use sift_testkit::clock::{Counting, Still, Ticking, until};
use sift_testkit::latch::Latch;

use crate::Tested;

const LEAST: Duration = Duration::from_nanos(1);
const LOOKS: u64 = 3;
const A_MOMENT: Duration = Duration::from_millis(1);
const A_MINUTE: Duration = Duration::from_mins(1);
const A_NIGHT: Duration = Duration::from_hours(8);

#[derive(Default)]
struct Watched {
    still: Still,
    looks: AtomicU64,
    ahead: Mutex<Duration>,
    leaving: AtomicBool,
}

impl Watched {
    fn turned(&self, span: Duration) -> bool {
        *locked(&self.ahead) = span;
        until(|| locked(&self.ahead).is_zero());
        self.slept(Duration::ZERO)
    }

    fn leave_time(&self) {
        self.leaving.store(true, Ordering::SeqCst);
    }

    fn slept(&self, span: Duration) -> bool {
        self.still.advance(span);
        let wanted = self.looks.load(Ordering::SeqCst).saturating_add(LOOKS);
        until(|| self.looks.load(Ordering::SeqCst) >= wanted);
        true
    }
}

impl Clock for Watched {
    fn now(&self) -> Moment {
        self.looks.fetch_add(1, Ordering::SeqCst);
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        assert!(!span.is_zero());
        if self.leaving.load(Ordering::SeqCst) {
            self.still.advance(span);
            assert!(Latch::default().closed_after(A_MOMENT));
            return;
        }
        let mut ahead = locked(&self.ahead);
        let step = ahead.min(A_MINUTE);
        self.still.advance(step);
        *ahead = ahead.saturating_sub(step);
        drop(ahead);
        if step.is_zero() {
            assert!(Latch::default().closed_after(A_MOMENT));
        }
    }
}

const CUT: &str = "cut";

const REFUSED: &str = "sift-model: it could not end itself and breaks off: refused\n";

const ENDING: WayOut = WayOut { leave: |_code| Err(io::Error::other("refused")), last: cut };

fn cut() -> ! {
    std::panic::resume_unwind(Box::new(CUT))
}

struct Left<Outcome> {
    outcome: Result<io::Result<Outcome>, String>,
    log: String,
}

fn caught<Outcome>(ending: WayOut, run: impl FnOnce(CutOff<'_>) -> io::Result<Outcome>) -> Left<Outcome> {
    let mut log = Vec::new();
    let cutting = CutOff { log: &mut log, ending };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(cutting)))
        .map_err(|how| how.downcast_ref::<&str>().copied().unwrap_or("another end").to_owned());
    Left { outcome, log: String::from_utf8_lossy(&log).into_owned() }
}

struct Open;

impl Read for Open {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        let ended = Latch::default().closed_after(A_NIGHT);
        assert!(ended);
        Ok(0)
    }
}

fn held_on<Outcome: Send + 'static>(
    input: impl Read + Send + 'static,
    work: impl FnOnce(Tethered, &Watched) -> io::Result<Outcome> + Send + 'static,
) -> Left<Outcome> {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    caught(ENDING, |cutting| {
        tethered(input, &clock, cutting, move |input| {
            let worked = work(input, &watched);
            watched.leave_time();
            worked
        })
    })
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
fn a_parting_has_one_second_packing_thirty_five_minutes_and_the_ways_out_their_codes() {
    assert_eq!((PARTING, PACKING), (Duration::from_secs(1), Duration::from_mins(35)));
    assert_eq!(STUCK_EXIT, 70);
}

#[test]
fn what_the_work_makes_of_its_input_is_handed_on() -> Tested {
    let read = held_on(&b"three calls"[..], |mut input, _clock| {
        let mut text = String::new();
        input.read_to_string(&mut text).map(|_| text)
    });
    assert_eq!(read.outcome??, "three calls");
    Ok(())
}

#[test]
fn work_that_outlasts_its_input_is_waited_for_until_the_parting_is_over_and_left_then() {
    let parted = |span: Duration| {
        held_on(io::empty(), move |input, clock| {
            drop(input);
            Ok(clock.turned(span))
        })
    };
    assert_finished(&parted(PARTING.saturating_sub(LEAST)));
    assert_cut(parted(PARTING), "the caller is gone and the model did not come to an end within 1 s");
}

#[test]
fn a_machine_that_sleeps_while_the_work_waits_does_not_end_it() {
    let slept = held_on(Open, |input, clock| {
        let slept = clock.slept(A_NIGHT);
        drop(input);
        Ok(slept)
    });
    assert_finished(&slept);
}

#[test]
fn work_whose_input_stays_open_is_never_hurried() {
    let attended = held_on(io::empty(), |mut input, clock| {
        let read = input.read(&mut [0_u8; 8]).is_ok_and(|count| count == 0);
        Ok(clock.turned(PACKING.saturating_add(A_MINUTE)) && read)
    });
    assert_finished(&attended);
}

#[test]
fn work_that_failed_hands_its_fault_back_and_says_nothing_itself() {
    let failed: Left<bool> = held_on(Open, |input, _clock| {
        drop(input);
        Err(io::Error::other("the caller hung up in the middle of a message"))
    });
    let said = failed.outcome.ok().and_then(Result::err).map(|error| error.to_string());
    let wanted = Some("the caller hung up in the middle of a message".to_owned());
    assert_eq!((said, failed.log), (wanted, String::new()));
}

struct Interrupting {
    left: Option<io::ErrorKind>,
}

impl Read for Interrupting {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        self.left.take().map_or(Ok(0), |kind| Err(kind.into()))
    }
}

#[test]
fn an_input_that_was_interrupted_is_read_on_and_one_that_ended_stays_ended() -> Tested {
    let input = Interrupting { left: Some(io::ErrorKind::Interrupted) }.chain(&b"three"[..]);
    let worked = held_on(input, |mut input, _clock| {
        let mut heard = Vec::new();
        input.read_to_end(&mut heard)?;
        input.read_to_end(&mut heard).map(|again| (heard, again))
    });
    assert_eq!(worked.outcome??, (b"three".to_vec(), 0));
    Ok(())
}

#[test]
fn work_that_breaks_off_is_an_error_and_not_waited_for() {
    let clock: Arc<dyn Clock> = Arc::new(Counting::default());
    let broken = caught(ENDING, |cutting| {
        tethered(io::empty(), &clock, cutting, |input| -> io::Result<()> {
            drop(input);
            std::panic::resume_unwind(Box::new("broken in the test"));
        })
    });
    let error = broken.outcome.ok().and_then(Result::err).map_or_else(String::new, |error| error.to_string());
    assert!(error.starts_with("the model's thread broke off: "), "{error}: {}", broken.log);
}

#[test]
fn a_model_that_is_not_packed_within_thirty_five_minutes_ends_the_program_and_says_so() {
    let ticking = Ticking::default();
    ticking.tick(A_MINUTE);
    let clock: Arc<dyn Clock> = Arc::new(ticking);
    let vigil = Vigil::packing(&clock);
    let watch = vigil.watch();
    let kept = caught(ENDING, |cutting| {
        watch.keep(cutting);
        Ok(())
    });
    drop(vigil);
    let said = "sift-model: the model was not packed within 35 min: the program ends without it";
    assert_eq!((kept.outcome.err().as_deref(), kept.log), (Some(CUT), format!("{said}\n{REFUSED}")));
}

#[test]
fn a_model_that_was_packed_in_time_ends_the_watch_in_silence() {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let vigil = Vigil::packing(&clock);
    let watch = vigil.watch();
    drop(vigil);
    let kept = caught(ENDING, |cutting| {
        watch.keep(cutting);
        Ok(())
    });
    assert_eq!((kept.outcome.map(|outcome| outcome.is_ok()), kept.log), (Ok(true), String::new()));
}

#[test]
fn input_handed_out_of_the_work_is_read_on_after_the_work_is_over() -> Tested {
    let handed: Left<Tethered> = held_on(&b"three"[..], |input, _clock| Ok(input));
    let mut input = handed.outcome??;
    let mut heard = Vec::new();
    input.read_to_end(&mut heard)?;
    assert_eq!((heard, handed.log), (b"three".to_vec(), String::new()));
    Ok(())
}

#[test]
fn a_way_out_that_returns_is_followed_by_the_last_one_and_says_nothing_more() {
    let ticking = Ticking::default();
    ticking.tick(A_MINUTE);
    let clock: Arc<dyn Clock> = Arc::new(ticking);
    let vigil = Vigil::packing(&clock);
    let watch = vigil.watch();
    let leaving = WayOut { leave: |_code| Ok(()), last: cut };
    let kept = caught(leaving, |cutting| {
        watch.keep(cutting);
        Ok(())
    });
    drop(vigil);
    let said = "sift-model: the model was not packed within 35 min: the program ends without it\n";
    assert_eq!((kept.outcome.err().as_deref(), kept.log), (Some(CUT), said.to_owned()));
}

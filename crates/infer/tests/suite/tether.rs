use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_infer::serve::ModelServing;
use sift_infer::tether::{
    CutOff, FORSAKEN_LOAD, LOADING, PARTING, STUCK_EXIT, Tethered, UNLOADED_EXIT, WayOut, tethered,
};
use sift_proto::message::Message;
use sift_proto::stream::receive;
use sift_testkit::clock::{Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::model;
use crate::serve::{TOKEN, call, described, encoded, hello, vectors};

pub(crate) const LEAST: Duration = Duration::from_nanos(1);
const LOOKS: u64 = 3;
const A_MOMENT: Duration = Duration::from_millis(1);
pub(crate) const A_MINUTE: Duration = Duration::from_mins(1);
pub(crate) const A_NIGHT: Duration = Duration::from_hours(8);

#[derive(Default)]
pub(crate) struct Watched {
    pub(crate) still: Still,
    looks: AtomicU64,
    ahead: Mutex<Duration>,
}

impl Watched {
    pub(crate) fn looks(&self) -> u64 {
        self.looks.load(Ordering::SeqCst)
    }

    pub(crate) fn turn(&self, span: Duration) {
        *locked(&self.ahead) = span;
    }

    pub(crate) fn turned(&self, span: Duration) -> bool {
        self.turn(span);
        until(|| locked(&self.ahead).is_zero());
        self.slept(Duration::ZERO)
    }

    pub(crate) fn slept(&self, span: Duration) -> bool {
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

pub(crate) const CUT: &str = "cut";

pub(crate) const REFUSED: &str = "sift-model: it could not end itself and breaks off: refused\n";

pub(crate) const ENDING: WayOut = WayOut { leave: |_code| Err(io::Error::other("refused")), last: cut };

pub(crate) fn cut() -> ! {
    std::panic::resume_unwind(Box::new(CUT))
}

pub(crate) struct Left<Outcome> {
    pub(crate) outcome: Result<io::Result<Outcome>, String>,
    pub(crate) log: String,
}

pub(crate) fn caught<Outcome>(ending: WayOut, run: impl FnOnce(CutOff<'_>) -> io::Result<Outcome>) -> Left<Outcome> {
    let mut log = Vec::new();
    let cutting = CutOff { log: &mut log, ending };
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(cutting)))
        .map_err(|how| how.downcast_ref::<&str>().copied().unwrap_or("another end").to_owned());
    Left { outcome, log: String::from_utf8_lossy(&log).into_owned() }
}

fn left<Outcome: Send + 'static>(
    input: impl Read + Send + 'static,
    clock: &Arc<dyn Clock>,
    work: impl FnOnce(Tethered) -> Outcome + Send + 'static,
) -> Left<Outcome> {
    caught(ENDING, |cutting| tethered(input, clock, cutting, work))
}

pub(crate) struct Open;

impl Read for Open {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        let ended = Latch::default().closed_after(A_NIGHT);
        assert!(ended);
        Ok(0)
    }
}

fn held(work: impl FnOnce(Tethered, &Watched) -> bool + Send + 'static) -> Left<bool> {
    held_on(io::empty(), work)
}

fn held_on(
    input: impl Read + Send + 'static,
    work: impl FnOnce(Tethered, &Watched) -> bool + Send + 'static,
) -> Left<bool> {
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    left(input, &clock, move |input| work(input, &watched))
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
fn a_load_has_the_engines_ten_minutes_and_a_call_one_second_once_the_caller_is_gone() {
    assert_eq!((LOADING, PARTING), (Duration::from_mins(10), Duration::from_secs(1)));
    assert_eq!((FORSAKEN_LOAD, STUCK_EXIT, UNLOADED_EXIT), (Duration::from_secs(10), 70, 71));
}

#[test]
fn what_the_work_makes_of_its_input_is_handed_on() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Watched::default());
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
    assert_cut(parted(PARTING), "the caller is gone and the model did not come to an end within 1 s");
}

fn loading_for(span: Duration) -> Left<bool> {
    held_on(Open, move |input, clock| {
        let looked = clock.turned(span);
        drop(input);
        looked
    })
}

#[test]
fn work_that_does_not_come_to_its_input_is_waited_for_until_the_loading_is_over() {
    assert_finished(&loading_for(LOADING.saturating_sub(LEAST)));
}

#[test]
fn work_that_has_not_come_to_its_input_when_the_loading_is_over_is_left() {
    assert_cut(loading_for(LOADING), "the model was not loaded within 10 min");
}

#[test]
fn a_load_whose_caller_is_gone_is_left_after_ten_seconds_and_not_before() {
    let finished = held(|input, clock| {
        let looked = clock.turned(FORSAKEN_LOAD.saturating_sub(LEAST));
        drop(input);
        looked
    });
    assert_finished(&finished);
    let forsaken = held(|_input, clock| {
        while clock.slept(Duration::from_secs(1)) {}
        false
    });
    assert_cut(forsaken, "the caller is gone and the model was not loaded within 10 s");
}

#[test]
fn a_machine_that_sleeps_while_the_model_loads_does_not_end_the_load() {
    let loading = held_on(Open, |input, clock| {
        let slept = clock.slept(A_NIGHT);
        drop(input);
        slept
    });
    assert_finished(&loading);
}

#[test]
fn work_whose_input_stays_open_is_never_hurried() {
    let attended = held(|mut input, clock| {
        let read = input.read(&mut [0_u8; 8]).is_ok_and(|count| count == 0);
        clock.turned(LOADING.saturating_add(A_MINUTE)) && read
    });
    assert_finished(&attended);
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
    let clock: Arc<dyn Clock> = Arc::new(Watched::default());
    let input = Interrupting { left: Some(io::ErrorKind::Interrupted) }.chain(&b"three"[..]);
    let worked = left(input, &clock, |mut input| {
        let mut heard = Vec::new();
        input.read_to_end(&mut heard)?;
        input.read_to_end(&mut heard).map(|again| (heard, again))
    });
    assert_eq!(worked.outcome???, (b"three".to_vec(), 0));
    Ok(())
}

struct Patient {
    clock: Arc<Watched>,
    written: Vec<u8>,
    flushes: usize,
}

impl Write for Patient {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes = self.flushes.saturating_add(1);
        assert!(self.flushes != 2 || self.clock.turned(PARTING.saturating_add(LEAST)));
        Ok(())
    }
}

#[test]
fn a_caller_that_says_goodbye_and_stays_is_answered_all_it_asked_before() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let ask = |id: u64| Message::Encode { call: call(id), rows: vec![vec![1, 5, 2]] };
    let said = io::Cursor::new(encoded(&[hello(), ask(1), ask(2), ask(3), Message::Bye])?).chain(Open);
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let (serving, described) = (Arc::clone(&clock), described(&package));
    let worked = left(said, &clock, move |input| {
        let mut to = Patient { clock: watched, written: Vec::new(), flushes: 0 };
        let worker = ModelServing { model: &loaded, described: &described, clock: &serving, journal: None };
        worker.serve(TOKEN, input, &mut to).map(|()| to.written)
    });
    let written = worked.outcome???;
    let mut from = written.as_slice();
    let mut answered = Vec::new();
    while let Some(message) = receive(&mut from)? {
        answered.extend(vectors(Some(&message)).map(|(id, _, _)| id));
    }
    assert_eq!(answered, [1, 2, 3]);
    Ok(())
}

struct Deaf {
    clock: Arc<Watched>,
    flushes: usize,
}

impl Write for Deaf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.flushes = self.flushes.saturating_add(1);
        while self.flushes > 1 && self.clock.turned(PARTING) {}
        Ok(())
    }
}

#[test]
fn a_caller_that_says_goodbye_and_goes_is_not_waited_for_beyond_the_parting() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let ask = |id: u64| Message::Encode { call: call(id), rows: vec![vec![1, 5, 2]] };
    let said = io::Cursor::new(encoded(&[hello(), ask(1), ask(2), Message::Bye])?);
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let (serving, described) = (Arc::clone(&clock), described(&package));
    let worked = left(said, &clock, move |input| {
        let mut to = Deaf { clock: watched, flushes: 0 };
        let worker = ModelServing { model: &loaded, described: &described, clock: &serving, journal: None };
        worker.serve(TOKEN, input, &mut to).is_ok()
    });
    assert_cut(worked, "the caller is gone and the model did not come to an end within 1 s");
    Ok(())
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

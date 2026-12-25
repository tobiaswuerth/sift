use std::error::Error;
use std::io::{self, Cursor, Read};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline, Moment};
use sift_infer::loaded::Loaded;
use sift_infer::serve::ModelServing;
use sift_infer::tether::Vigil;
use sift_model::package::Package;
use sift_proto::message::{Message, Ticket};
use sift_proto::stream::receive;
use sift_testkit::clock::{Counting, Still, until};
use sift_testkit::latch::Latch;
use sift_testkit::tiny::TinyModel;

use tempfile::TempDir;

use crate::Tested;
use crate::rig::{WIDTH, model};
use crate::serve::{TOKEN, call, described, encoded, hello, refusal, vectors};
use crate::tether::Watched;

const HEARD: Duration = Duration::from_secs(8);
const A_SECOND: Duration = Duration::from_secs(1);
const A_LITTLE: Duration = Duration::from_millis(50);

#[derive(Default)]
struct Runs {
    names: Mutex<Vec<String>>,
}

impl Clock for Runs {
    fn now(&self) -> Moment {
        locked(&self.names).extend(std::thread::current().name().map(str::to_owned));
        Moment::default()
    }

    fn rest(&self, _span: Duration) {}
}

impl Runs {
    fn of_callers(&self) -> Vec<String> {
        let mut names = locked(&self.names).clone();
        names.retain(|name| CALLERS.contains(&name.as_str()));
        names.into_iter().step_by(2).collect()
    }
}

const CALLERS: [&str; 3] = ["first", "second", "third"];

pub(crate) struct Fed {
    pub(crate) pieces: Receiver<Vec<u8>>,
    pub(crate) held: Cursor<Vec<u8>>,
    pub(crate) wanting: Arc<AtomicUsize>,
}

impl Read for Fed {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let read = self.held.read(buf)?;
        if read > 0 {
            return Ok(read);
        }
        self.wanting.fetch_add(1, Ordering::SeqCst);
        match self.pieces.recv_timeout(HEARD) {
            Ok(piece) => self.held = Cursor::new(piece),
            Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
            Err(RecvTimeoutError::Disconnected) => return Ok(0),
        }
        self.held.read(buf)
    }
}

struct Caller {
    feeding: Sender<Vec<u8>>,
    wanting: Arc<AtomicUsize>,
    serving: JoinHandle<io::Result<Vec<u8>>>,
}

fn asked(call: Ticket) -> Message {
    Message::Encode { call, rows: vec![vec![1, 5, 2]] }
}

impl Caller {
    fn waiting(name: &str, loaded: &Loaded, package: &Package, first: Ticket) -> Result<Self, Box<dyn Error>> {
        let counting = Arc::new(Counting::default());
        let caller = Self::begun(name, loaded, package, Arc::<Counting>::clone(&counting))?;
        caller.feeding.send(encoded(&[hello(), asked(first)])?)?;
        until(|| counting.reads() > 0);
        Ok(caller)
    }

    fn begun(name: &str, loaded: &Loaded, package: &Package, clock: Arc<dyn Clock>) -> Result<Self, Box<dyn Error>> {
        let (feeding, pieces) = channel();
        let wanting = Arc::new(AtomicUsize::new(0));
        let from = Fed { pieces, held: Cursor::default(), wanting: Arc::clone(&wanting) };
        let (model, described) = (loaded.clone(), described(package));
        let serving = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
            let mut to = Vec::new();
            let serving = ModelServing { model: &model, described: &described, clock: &clock, journal: None };
            serving.serve(TOKEN, from, &mut to).map(|()| to)
        })?;
        Ok(Self { feeding, wanting, serving })
    }

    fn ask(&self, call: Ticket) -> Tested {
        until(|| self.wanting.load(Ordering::SeqCst) == 2);
        self.feeding.send(encoded(&[asked(call)])?)?;
        until(|| self.wanting.load(Ordering::SeqCst) == 3);
        Ok(())
    }

    fn answered(self) -> Result<Vec<u64>, Box<dyn Error>> {
        drop(self.feeding);
        let written = self.serving.join().map_err(|_broke| "a caller broke off")??;
        let mut from = written.as_slice();
        let mut answered = Vec::new();
        while let Some(message) = receive(&mut from)? {
            answered.extend(vectors(Some(&message)).map(|(id, _, _)| id));
        }
        Ok(answered)
    }
}

struct Shared {
    _folder: TempDir,
    package: Package,
    loaded: Loaded,
    runs: Arc<Runs>,
}

fn shared() -> Result<Shared, Box<dyn Error>> {
    let (folder, package, loaded) = model(TinyModel::Qwen3)?;
    let runs = Arc::new(Runs::default());
    let clock: Arc<dyn Clock> = Arc::<Runs>::clone(&runs);
    Ok(Shared { _folder: folder, package, loaded: loaded.watched(Vigil::begin(&clock)), runs })
}

fn running(loaded: &Loaded) -> Result<impl Sized, Box<dyn Error>> {
    let line = loaded.line();
    line.join(&call(1), Deadline::never());
    Ok(line.turn(&Still::default()).ok_or("a turn")?)
}

const fn urgent(id: u64) -> Ticket {
    Ticket { id, urgent: true, budget_ms: 0 }
}

#[test]
fn an_urgent_call_of_one_caller_is_run_before_the_bulk_calls_other_callers_asked_first() -> Tested {
    let Shared { _folder, package, loaded, runs } = shared()?;
    let running = running(&loaded)?;
    let calls = [call(1), call(1), urgent(1)];
    let callers = CALLERS.iter().zip(calls).map(|(name, first)| Caller::waiting(name, &loaded, &package, first));
    let callers = callers.collect::<Result<Vec<_>, _>>()?;
    drop(running);
    for caller in callers {
        assert_eq!(caller.answered()?, [1]);
    }
    assert_eq!(runs.of_callers(), ["third", "first", "second"]);
    Ok(())
}

#[test]
fn an_urgent_call_of_a_caller_whose_bulk_call_waits_is_run_before_the_bulk_calls_of_all() -> Tested {
    let Shared { _folder, package, loaded, runs } = shared()?;
    let running = running(&loaded)?;
    let first = Caller::waiting("first", &loaded, &package, call(1))?;
    let second = Caller::waiting("second", &loaded, &package, call(1))?;
    second.ask(urgent(2))?;
    drop(running);
    assert_eq!(first.answered()?, [1]);
    assert_eq!(second.answered()?, [2, 1]);
    assert_eq!(runs.of_callers(), ["second", "first", "second"]);
    Ok(())
}

#[test]
fn a_call_whose_time_passed_before_its_turn_came_is_refused_while_another_runs_and_holds_up_nobody() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let running = running(&loaded)?;
    let watched = Arc::new(Watched::default());
    let clock: Arc<dyn Clock> = Arc::<Watched>::clone(&watched);
    let (model, described) = (loaded.clone(), described(&package));
    let wire = encoded(&[hello(), asked(Ticket { id: 4, urgent: true, budget_ms: 5 })])?;
    let calling = std::thread::spawn(move || {
        let mut output = Vec::new();
        let serving = ModelServing { model: &model, described: &described, clock: &clock, journal: None };
        serving.serve(TOKEN, Cursor::new(wire), &mut output).map(|()| output)
    });
    until(|| watched.looks() > 1);
    assert!(watched.slept(Duration::from_millis(4)));
    assert!(!calling.is_finished());
    watched.still.advance(Duration::from_millis(1));
    let output = calling.join().map_err(|_broke| "the caller broke off")??;
    let mut from = output.as_slice();
    assert!(matches!(receive(&mut from)?, Some(Message::Ready(_))));
    let said = "the time given to this call had passed before its turn came: ask again, or give it more time";
    assert_eq!(refusal(receive(&mut from)?.as_ref()), Some((4, said)));
    drop(running);
    let answered = crate::serve::replies(
        &loaded,
        &package,
        &encoded(&[hello(), asked(Ticket { id: 5, urgent: false, budget_ms: 5 })])?,
    )?;
    assert_eq!(vectors(answered.get(1)).map(|(id, _, _)| id), Some(5));
    Ok(())
}

struct Leaping {
    still: Still,
    looks: AtomicU64,
    leaps_at: u64,
}

impl Clock for Leaping {
    fn now(&self) -> Moment {
        if self.looks.fetch_add(1, Ordering::SeqCst) == self.leaps_at {
            self.still.advance(Duration::from_secs(1));
        }
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
    }
}

#[test]
fn a_call_whose_time_passes_while_the_model_works_on_it_is_refused_and_the_next_one_answered() -> Tested {
    let (_folder, package, loaded) = model(TinyModel::Qwen3)?;
    let long = vec![[1, 5, 2].repeat(21); 40];
    let late = "the time given to this call passed while the model worked on it: ask again, ask for less, or give it \
                more time";
    let mut told = Vec::new();
    for leaps_at in 1..16 {
        let clock: Arc<dyn Clock> = Arc::new(Leaping { still: Still::default(), looks: AtomicU64::new(0), leaps_at });
        let hurried = Ticket { id: 4, urgent: true, budget_ms: 500 };
        let wire = encoded(&[hello(), Message::Encode { call: hurried, rows: long.clone() }])?;
        let mut output = Vec::new();
        let described = described(&package);
        let serving = ModelServing { model: &loaded, described: &described, clock: &clock, journal: None };
        serving.serve(TOKEN, Cursor::new(wire), &mut output)?;
        let mut from = output.as_slice();
        assert!(matches!(receive(&mut from)?, Some(Message::Ready(_))));
        let first = receive(&mut from)?;
        told.push(refusal(first.as_ref()).map_or_else(|| "answered".to_owned(), |(_, reason)| reason.to_owned()));
        assert_eq!(loaded.embed(&[vec![1, 5, 2]])?.len(), WIDTH);
    }
    assert!(told.contains(&late.to_owned()) && told.last().is_some_and(|last| last == "answered"), "{told:?}");
    Ok(())
}

#[test]
fn a_caller_keeps_its_place_in_the_line_when_a_call_no_more_urgent_follows() -> Tested {
    for kind in [call, urgent] {
        let Shared { _folder, package, loaded, runs } = shared()?;
        let running = running(&loaded)?;
        let first = Caller::waiting("first", &loaded, &package, kind(1))?;
        let second = Caller::waiting("second", &loaded, &package, kind(1))?;
        first.ask(kind(2))?;
        drop(running);
        assert_eq!(first.answered()?, [1, 2]);
        assert_eq!(second.answered()?, [1]);
        assert_eq!(runs.of_callers(), ["first", "second", "first"]);
    }
    Ok(())
}

#[derive(Default)]
struct LastMoment {
    still: Still,
    heard: AtomicUsize,
    asking: Mutex<Option<Asking>>,
}

struct Asking {
    feeding: Sender<Vec<u8>>,
    call: Vec<u8>,
}

impl Clock for LastMoment {
    fn now(&self) -> Moment {
        let serving = std::thread::current().name() == Some("second");
        self.heard.fetch_add(usize::from(!serving), Ordering::SeqCst);
        let asking = if serving { locked(&self.asking).take() } else { None };
        if let Some(Asking { feeding, call }) = asking {
            let heard = self.heard.load(Ordering::SeqCst);
            self.still.advance(A_SECOND);
            assert_eq!(feeding.send(call), Ok(()));
            until(|| self.heard.load(Ordering::SeqCst) > heard);
            assert!(Latch::default().closed_after(A_LITTLE));
        }
        self.still.now()
    }

    fn rest(&self, _span: Duration) {}
}

#[test]
fn an_urgent_call_that_comes_as_the_time_of_a_bulk_one_passes_is_run_all_the_same() -> Tested {
    let Shared { _folder, package, loaded, .. } = shared()?;
    let clock = Arc::new(LastMoment::default());
    let running = running(&loaded)?;
    let second = Caller::begun("second", &loaded, &package, Arc::<LastMoment>::clone(&clock))?;
    second.feeding.send(encoded(&[hello(), asked(Ticket { budget_ms: 1000, ..call(1) })])?)?;
    until(|| clock.heard.load(Ordering::SeqCst) == 1);
    let call = encoded(&[asked(Ticket { budget_ms: 60_000, ..urgent(2) })])?;
    *locked(&clock.asking) = Some(Asking { feeding: second.feeding.clone(), call });
    until(|| locked(&clock.asking).is_none() && clock.heard.load(Ordering::SeqCst) == 2);
    drop(running);
    assert_eq!(second.answered()?, [2]);
    Ok(())
}

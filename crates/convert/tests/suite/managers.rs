use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_convert::{
    Allotment, CONVERT_IDLE, ConvertFault, Converter, ConverterKind, Converters, DRAWING_VERSION, MEMORY_CAP, Opener,
    TurnEnd, Unfolding,
};
use sift_core::time::Clock;
use sift_proto::block::Piece;
use sift_proto::converting::Sent;
use sift_proto::readout::Readout;
use sift_testkit::clock::Still;
use sift_testkit::converter::read_whole;
use sift_testkit::latch::Latch;

use crate::{ALLOTTED, PATIENCE, Tested};

#[derive(Clone, Copy)]
enum Action {
    Work,
    End,
    Refuse,
    WorkAndBreak,
}

struct Scripted {
    action: Mutex<Action>,
    calls: AtomicUsize,
    broken: AtomicBool,
    entered: Option<Arc<Latch>>,
    gate: Option<Arc<Latch>>,
}

impl Scripted {
    const fn new(action: Action) -> Self {
        Self {
            action: Mutex::new(action),
            calls: AtomicUsize::new(0),
            broken: AtomicBool::new(false),
            entered: None,
            gate: None,
        }
    }
}

impl Converter for Scripted {
    fn kind(&self, name: &str) -> Option<ConverterKind> {
        Path::new(name)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("log"))
            .then(|| ConverterKind { name: "plain".to_owned(), version: 4, nests: false })
    }

    fn allotment(&self) -> Allotment {
        ALLOTTED
    }

    fn convert(&self, _name: &str, _sent: &Sent, _unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let (Some(entered), Some(gate)) = (&self.entered, &self.gate) {
            entered.release();
            gate.closed_after(PATIENCE);
        }
        let action = self.action.lock().map_or(Action::Work, |held| *held);
        match action {
            Action::Work | Action::WorkAndBreak => {
                if matches!(action, Action::WorkAndBreak) {
                    self.broken.store(true, Ordering::SeqCst);
                }
                Ok(TurnEnd::Read)
            }
            Action::End => Err(ConvertFault::Ended("ended".to_owned())),
            Action::Refuse => Err(ConvertFault::Refused("refused".to_owned())),
        }
    }

    fn broken(&self) -> Option<ConvertFault> {
        self.broken.load(Ordering::SeqCst).then(|| ConvertFault::Ended("broken".to_owned()))
    }
}

fn as_clock(clock: Arc<Still>) -> Arc<dyn Clock> {
    clock
}

#[test]
fn a_worker_starts_on_first_use_and_rests_after_idle() -> Tested {
    let starts = Arc::new(AtomicUsize::new(0));
    let clock = Arc::new(Still::default());
    let shared = as_clock(Arc::clone(&clock));
    let counted = Arc::clone(&starts);
    let open: Opener = Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        let held: Arc<dyn Converter> = Arc::new(Scripted::new(Action::Work));
        Ok(held)
    });
    let converters = Converters::new(open, shared, CONVERT_IDLE, ALLOTTED);
    converters.rest();
    read_whole(converters.as_ref(), "a.log", Vec::new()).map_err(|fault| fault.to_string())?;
    read_whole(converters.as_ref(), "b.log", Vec::new()).map_err(|fault| fault.to_string())?;
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    clock.advance(CONVERT_IDLE);
    converters.rest();
    read_whole(converters.as_ref(), "c.log", Vec::new()).map_err(|fault| fault.to_string())?;
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    assert_eq!(converters.kind("a.log"), Some(ConverterKind { name: "plain".to_owned(), version: 4, nests: false }));
    assert_eq!(converters.drawing(), DRAWING_VERSION);
    assert_eq!(converters.kind("a.txt"), None);
    Ok(())
}

#[test]
fn a_worker_in_use_is_not_rested_but_a_stale_one_is_restarted() -> Tested {
    let starts = Arc::new(AtomicUsize::new(0));
    let clock = Arc::new(Still::default());
    let shared = as_clock(Arc::clone(&clock));
    let entered = Arc::new(Latch::default());
    let gate = Arc::new(Latch::default());
    let opening = Arc::clone(&starts);
    let entered_in_open = Arc::clone(&entered);
    let gate_in_open = Arc::clone(&gate);
    let open: Opener = Arc::new(move || {
        opening.fetch_add(1, Ordering::SeqCst);
        let mut worker = Scripted::new(Action::Work);
        worker.entered = Some(Arc::clone(&entered_in_open));
        worker.gate = Some(Arc::clone(&gate_in_open));
        let held: Arc<dyn Converter> = Arc::new(worker);
        Ok(held)
    });
    let converters = Converters::new(open, shared, CONVERT_IDLE, ALLOTTED);
    let used = Arc::clone(&converters);
    let caller = std::thread::spawn(move || read_whole(used.as_ref(), "a.log", Vec::new()).map(|_| ()));
    while entered.closed_after(Duration::ZERO) {
        std::thread::yield_now();
    }
    clock.advance(CONVERT_IDLE);
    converters.rest();
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    gate.release();
    caller.join().map_err(|_panicked| "a caller panicked")?.map_err(|fault| fault.to_string())?;
    converters.rest();
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    clock.advance(CONVERT_IDLE);
    converters.rest();
    read_whole(converters.as_ref(), "b.log", Vec::new()).map_err(|fault| fault.to_string())?;
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn a_broken_worker_is_started_anew_at_the_next_call() -> Tested {
    let starts = Arc::new(AtomicUsize::new(0));
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let opening = Arc::clone(&starts);
    let open: Opener = Arc::new(move || {
        opening.fetch_add(1, Ordering::SeqCst);
        let action = if opening.load(Ordering::SeqCst) == 1 { Action::WorkAndBreak } else { Action::Work };
        let held: Arc<dyn Converter> = Arc::new(Scripted::new(action));
        Ok(held)
    });
    let converters = Converters::new(open, clock, CONVERT_IDLE, ALLOTTED);
    read_whole(converters.as_ref(), "a.log", Vec::new()).map_err(|fault| fault.to_string())?;
    read_whole(converters.as_ref(), "b.log", Vec::new()).map_err(|fault| fault.to_string())?;
    assert_eq!(starts.load(Ordering::SeqCst), 2);
    Ok(())
}

#[test]
fn a_failed_start_an_ended_worker_and_a_refusal_are_told_apart() {
    let starts = Arc::new(AtomicUsize::new(0));
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let opening = Arc::clone(&starts);
    let open: Opener = Arc::new(move || {
        let number = opening.fetch_add(1, Ordering::SeqCst);
        let action = match number {
            0 => {
                return Err(ConvertFault::Unreachable("start failed".to_owned()));
            }
            1 => Action::End,
            _ => Action::Refuse,
        };
        let held: Arc<dyn Converter> = Arc::new(Scripted::new(action));
        Ok(held)
    });
    let converters = Converters::new(open, clock, CONVERT_IDLE, ALLOTTED);
    assert_eq!(
        read_whole(converters.as_ref(), "a.log", Vec::new()).err().map(|fault| fault.to_string()),
        Some("start failed".to_owned())
    );
    assert_eq!(
        read_whole(converters.as_ref(), "a.log", Vec::new()).err().map(|fault| fault.to_string()),
        Some("ended".to_owned())
    );
    assert_eq!(
        read_whole(converters.as_ref(), "a.log", Vec::new()).err().map(|fault| fault.to_string()),
        Some("refused".to_owned())
    );
    assert_eq!(starts.load(Ordering::SeqCst), 3);
    assert_eq!(
        read_whole(converters.as_ref(), "a.log", Vec::new()).err().map(|fault| fault.to_string()),
        Some("refused".to_owned())
    );
    assert_eq!(starts.load(Ordering::SeqCst), 3);
}

#[test]
fn a_converter_without_a_broken_answer_is_not_broken() {
    struct Quiet;
    impl Converter for Quiet {
        fn kind(&self, _name: &str) -> Option<ConverterKind> {
            None
        }
        fn allotment(&self) -> Allotment {
            ALLOTTED
        }
        fn convert(&self, _name: &str, _sent: &Sent, _unfolding: &mut Unfolding) -> Result<TurnEnd, ConvertFault> {
            Ok(TurnEnd::Read)
        }
    }
    assert_eq!(Quiet.broken(), None);
}

#[test]
fn the_real_program_runs_behind_the_converters_and_a_missing_one_is_unreachable() -> Tested {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let missing = Converters::spawned(Path::new("no-such-sift-convert"), Arc::clone(&clock), PATIENCE, MEMORY_CAP);
    assert!(
        read_whole(missing.as_ref(), "a.log", Vec::new())
            .err()
            .is_some_and(|fault| fault.to_string().contains("no-such-sift-convert"))
    );
    let program = Path::new(env!("CARGO_BIN_EXE_sift-convert"));
    let converters = Converters::spawned(program, clock, PATIENCE, MEMORY_CAP);
    let blocks = read_whole(converters.as_ref(), "a.log", b"one two".to_vec()).map_err(|fault| fault.to_string())?;
    assert_eq!(
        blocks,
        Readout::whole(vec![Piece {
            kind: sift_core::text::Kind::Paragraph,
            text: "one two".to_owned(),
            place: None,
            marked: false
        }])
    );
    assert_eq!(converters.kind("a.log").map(|kind| kind.name), Some("plain".to_owned()));
    assert_eq!(converters.allotment(), Allotment { memory: MEMORY_CAP, patience: PATIENCE });
    Ok(())
}

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Moment};
use sift_infer::session::Breakdown;
use sift_infer::trial::{EngineTrying, TrialFault, trial_told};
use sift_model::libraries::ModelRoute;
use sift_model::package::Package;
use sift_model::trial::EngineTrial;
use sift_start::{Consulted, StartFault};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::rig::model;
use crate::session::runtime;

const A_LOOK: Duration = Duration::from_millis(1);

#[derive(Default)]
struct Stepping {
    still: Still,
    looks: AtomicU64,
}

impl Clock for Stepping {
    fn now(&self) -> Moment {
        if self.looks.fetch_add(1, Ordering::SeqCst) > 0 {
            self.still.advance(A_LOOK);
        }
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.advance(span);
    }
}

fn disk() -> Disk {
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    Disk::from(clock)
}

fn tried(package: &Package, falling: &[u64], reckoned: u64) -> Result<EngineTrial, TrialFault> {
    let told = RefCell::new(falling.iter().copied().collect::<VecDeque<u64>>());
    let free = || told.borrow_mut().pop_front().ok_or(StartFault::Late);
    let (clock, files) = (Stepping::default(), disk());
    let trying = EngineTrying { files: &files, clock: &clock, formula: package.formula(), free: &free, reckoned };
    trying.tried(|| runtime().map_err(|error| Breakdown::Runtime(error.to_string()))?.session(package, ModelRoute::Cpu))
}

#[test]
fn a_trial_says_what_the_free_memory_fell_by_and_the_tokens_of_five_timed_runs_a_second() -> Tested {
    let (_folder, embeds, _loaded) = model(TinyModel::Qwen3)?;
    let longest = embeds.formula().longest_row();
    let trial = tried(&embeds, &[10 << 30, (8 << 30) - 1], 2 << 30)?;
    let tokens_a_second = longest.min(256).saturating_mul(16).saturating_mul(5).saturating_mul(1_000);
    assert_eq!(trial, EngineTrial { mebibytes: 2_049, tokens_a_second });
    let (_other, ranks, _held) = model(TinyModel::Ranker)?;
    let pairs = ranks.formula().longest_row().min(384).saturating_mul(20).saturating_mul(5).saturating_mul(1_000);
    let ranked = tried(&ranks, &[10 << 30, 9 << 30], 1 << 30)?;
    assert_eq!(ranked, EngineTrial { mebibytes: 1_024, tokens_a_second: pairs });
    Ok(())
}

#[test]
fn a_trial_without_a_driver_or_with_a_fall_far_from_the_reckoned_one_is_refused_with_the_reason() -> Tested {
    let (_folder, embeds, _loaded) = model(TinyModel::Qwen3)?;
    let said = |falling: &[u64]| tried(&embeds, falling, 2 << 30).map_err(|fault| fault.to_string());
    let mute = "the driver does not say how much of the GPU's memory is free: it did not end in time";
    assert_eq!([said(&[]), said(&[1 << 30])], [0; 2].map(|_| Err(mute.to_owned())));
    let unlike = |held: &str| {
        Err(format!(
            "the GPU's free memory fell by {held} while the engine was loaded, where about 2.2 GB are usual: another \
             program took or gave back memory in that moment, so measure again"
        ))
    };
    assert_eq!([said(&[8 << 30, 8 << 30]), said(&[8 << 30, 9 << 30])], [0; 2].map(|_| unlike("0.0 GB")));
    assert_eq!(said(&[8 << 30, (7 << 30) + 1]), unlike("1.1 GB"));
    assert_eq!(said(&[8 << 30, (4 << 30) - 1]), unlike("4.3 GB"));
    let bounds = [said(&[8 << 30, 7 << 30]), said(&[8 << 30, 4 << 30])];
    assert_eq!(bounds.map(|trial| trial.map(|trial| trial.mebibytes)), [Ok(1_024), Ok(4_096)]);
    Ok(())
}

#[test]
fn a_trial_is_noted_beside_its_engine_and_told_in_one_line() -> Tested {
    let (_folder, embeds, _loaded) = model(TinyModel::Qwen3)?;
    let engine = tempfile::tempdir()?;
    fs::write(engine.path().join("trial.new"), "cut off")?;
    fs::write(engine.path().join("trial.json"), "an older one")?;
    let (left, free) = (RefCell::new(VecDeque::from([3_u64 << 30, 2 << 30, 2 << 30])), Stepping::default());
    let asked = || left.borrow_mut().pop_front().ok_or(StartFault::Late);
    let files = disk();
    let trying =
        EngineTrying { files: &files, clock: &free, formula: embeds.formula(), free: &asked, reckoned: 1 << 30 };
    let session = runtime()?.session(&embeds, ModelRoute::Cpu)?;
    let mut shown = Vec::new();
    trying.note(engine.path(), || Ok(session), &mut shown)?;
    let record = fs::read_to_string(engine.path().join("trial.json"))?;
    assert_eq!(EngineTrial::read(record.as_bytes())?.mebibytes, 1_024);
    assert_eq!(String::from_utf8_lossy(&shown), format!("{record}\n"));
    assert_eq!(fs::read_dir(engine.path())?.count(), 1);
    let failed = trying.note(engine.path(), || Err(Breakdown::Empty), &mut io::sink());
    let empty = "a row holds no token: every row needs at least one".to_owned();
    assert_eq!(failed.map_err(|fault| fault.to_string()), Err(empty));
    assert_eq!(fs::read_to_string(engine.path().join("trial.json"))?, record);
    Ok(())
}

#[test]
fn what_a_trial_in_a_program_of_its_own_says_is_read_and_an_end_without_it_is_told() -> Tested {
    let trial = EngineTrial { mebibytes: 1_100, tokens_a_second: 361_000 };
    let output = format!("{}\r\n", trial.written()).into_bytes();
    assert_eq!(trial_told(Ok(Consulted { code: Some(0), output: output.clone() }))?, trial);
    let said = |consulted| trial_told(consulted).err().map_or_default(|fault| fault.to_string());
    assert_eq!(said(Ok(Consulted { code: Some(1), output })), "the trial of the engine ended with the code 1");
    assert_eq!(said(Ok(Consulted { code: None, output: Vec::new() })), "the trial of the engine was cut off");
    let mute = said(Ok(Consulted { code: Some(0), output: Vec::new() }));
    assert!(mute.starts_with("the trial of the engine said what sift cannot read: "), "{mute}");
    Ok(())
}

struct Unwritable;

impl io::Write for Unwritable {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_trial_that_cannot_be_written_or_told_says_so() -> Tested {
    let (_folder, embeds, _loaded) = model(TinyModel::Qwen3)?;
    let still: Arc<dyn Clock> = Arc::new(Still::default());
    let files = Memory::from(still);
    let falling = RefCell::new([3_u64 << 30, 2 << 30].into_iter().cycle());
    let asked = || falling.borrow_mut().next().ok_or(StartFault::Late);
    let clock = Stepping::default();
    let trying =
        EngineTrying { files: &files, clock: &clock, formula: embeds.formula(), free: &asked, reckoned: 1 << 30 };
    let open = || runtime().map_err(|error| Breakdown::Runtime(error.to_string()))?.session(&embeds, ModelRoute::Cpu);
    let noted =
        |shown: &mut dyn io::Write| trying.note(Path::new("an-engine"), open, shown).map_err(|fault| fault.to_string());
    let untold = format!("what was measured cannot be told: {}", io::Error::from(io::ErrorKind::BrokenPipe));
    assert_eq!(noted(&mut Unwritable), Err(untold));
    files.faults.refuse_at(files.faults.changes().saturating_add(1));
    let unwritten = noted(&mut io::sink()).err().unwrap_or_default();
    assert!(unwritten.starts_with("what was measured cannot be written: "), "{unwritten}");
    Ok(())
}

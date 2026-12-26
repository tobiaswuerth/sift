use std::cell::RefCell;
use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::time::{Clock, Deadline, Moment};
use sift_infer::describer::describing_reader;
use sift_infer::pack::engine;
use sift_infer::package_trial::PackageTrial;
use sift_infer::regions::{ReaderBatching, RegionReader};
use sift_infer::session::Breakdown;
use sift_infer::trial::{
    BATCH_RUNS, EngineTrying, FILLED_WORDS, SEATS_RUNS, SeatsAsked, TrialFault, UsualMemory, rows_run, seats_run,
    trial_told,
};
use sift_model::libraries::ModelRoute;
use sift_model::package::{Device, Package};
use sift_model::trial::EngineTrial;
use sift_start::{Consulted, StartFault};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::engine::compile;
use crate::reading_decoder::bench;
use crate::reading_rungs::{NO_ENGINES_HERE, UNRECORDED};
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

fn loaded_run(package: &Package) -> Result<impl FnMut() -> Result<u64, Breakdown> + use<>, Breakdown> {
    let runtime = runtime().map_err(|error| Breakdown::Runtime(error.to_string()))?;
    Ok(rows_run(runtime.session(package, ModelRoute::Cpu)?, package.formula()))
}

fn tried(package: &Package, falling: &[u64], reckoned: u64) -> Result<EngineTrial, TrialFault> {
    let told = RefCell::new(falling.iter().copied().collect::<VecDeque<u64>>());
    let free = || told.borrow_mut().pop_front().ok_or(StartFault::Late);
    let (clock, files) = (Stepping::default(), disk());
    let trying = EngineTrying {
        files: &files,
        clock: &clock,
        free: &free,
        usual: UsualMemory::About(reckoned),
        runs: BATCH_RUNS,
    };
    trying.tried(|| loaded_run(package))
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
    let trying = EngineTrying {
        files: &files,
        clock: &free,
        free: &asked,
        usual: UsualMemory::About(1 << 30),
        runs: BATCH_RUNS,
    };
    let mut shown = Vec::new();
    trying.note(engine.path(), || loaded_run(&embeds), &mut shown)?;
    let record = fs::read_to_string(engine.path().join("trial.json"))?;
    assert_eq!(EngineTrial::read(record.as_bytes())?.mebibytes, 1_024);
    assert_eq!(String::from_utf8_lossy(&shown), format!("{record}\n"));
    assert_eq!(fs::read_dir(engine.path())?.count(), 1);
    let failed =
        trying.note(engine.path(), || Err::<fn() -> Result<u64, Breakdown>, _>(Breakdown::Empty), &mut io::sink());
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
    let trying = EngineTrying {
        files: &files,
        clock: &clock,
        free: &asked,
        usual: UsualMemory::About(1 << 30),
        runs: BATCH_RUNS,
    };
    let open = || loaded_run(&embeds);
    let noted =
        |shown: &mut dyn io::Write| trying.note(Path::new("an-engine"), open, shown).map_err(|fault| fault.to_string());
    let untold = format!("what was measured cannot be told: {}", io::Error::from(io::ErrorKind::BrokenPipe));
    assert_eq!(noted(&mut Unwritable), Err(untold));
    files.faults.refuse_at(files.faults.changes().saturating_add(1));
    let unwritten = noted(&mut io::sink()).err().unwrap_or_default();
    assert!(unwritten.starts_with("what was measured cannot be written: "), "{unwritten}");
    Ok(())
}

#[test]
fn a_trial_of_a_reader_fills_every_seat_with_a_region_of_the_most_pixels_and_counts_the_words() -> Tested {
    let bench = bench()?;
    let recipe = bench.package.recipe();
    let asked = SeatsAsked { rows: 3, side: recipe.most_pixels.isqrt() };
    let tried = |falling: [u64; 2]| {
        let told = RefCell::new(VecDeque::from(falling));
        let free = || told.borrow_mut().pop_front().ok_or(StartFault::Late);
        let (clock, files) = (Stepping::default(), disk());
        let usual = UsualMemory::AtLeast(2 << 30);
        let trying = EngineTrying { files: &files, clock: &clock, free: &free, usual, runs: SEATS_RUNS };
        let batching = ReaderBatching::whole(8);
        let open = || {
            let runtime = runtime().map_err(|error| Breakdown::Runtime(error.to_string()))?;
            Ok(seats_run(RegionReader::of(runtime, &bench.package, Device::Cpu, batching)?, asked))
        };
        trying.tried(open).map_err(|fault| fault.to_string())
    };
    assert_eq!(SeatsAsked::of_reader(recipe), SeatsAsked { rows: 16, side: 64 });
    let words = 3_u32.saturating_mul(FILLED_WORDS.min(recipe.most_words));
    let wanted = EngineTrial { mebibytes: 12_288, tokens_a_second: words.saturating_mul(1_000) };
    assert_eq!(tried([20 << 30, 8 << 30]), Ok(wanted));
    let moved = "the GPU's free memory fell by 1.1 GB while the engine was loaded, where at least 2.2 GB are usual: \
                 another program took or gave back memory in that moment, so measure again";
    assert_eq!(tried([20 << 30, 19 << 30]), Err(moved.to_owned()));
    Ok(())
}

#[test]
fn a_describer_s_seats_are_filled_with_its_largest_picture_too() -> Tested {
    let bench = describer_bench()?;
    let asked = SeatsAsked { rows: 2, side: bench.package.recipe().longest };
    let reader = describing_reader(runtime()?, &bench.package, Device::Cpu, ReaderBatching::whole(8))?;
    assert_eq!(SeatsAsked::of_describer(bench.package.recipe()), SeatsAsked { rows: 4, side: 24 });
    let mut run = seats_run(reader, asked);
    let words = u64::from(FILLED_WORDS.min(bench.package.recipe().most_words)).saturating_mul(2);
    assert_eq!([run()?, run()?], [words, words]);
    let empty = describing_reader(runtime()?, &bench.package, Device::Cpu, ReaderBatching::whole(8))?;
    let refused = seats_run(empty, SeatsAsked { rows: 2, side: 0 })().map_err(|breakdown| breakdown.to_string());
    let sizeless =
        "a picture of 0 by 0 pixels is empty or more than 200 times as long as wide: the reader cannot take it";
    assert_eq!(refused, Err(sizeless.to_owned()));
    Ok(())
}

#[test]
fn a_trial_opens_the_engine_of_each_kind_of_package_and_tells_the_runtimes_refusal() -> Tested {
    let (_folder, embeds, _loaded) = model(TinyModel::Qwen3)?;
    let (reading, describing) = (bench()?, describer_bench()?);
    let holds = |file: PathBuf| file.parent().and_then(Path::parent).map(Path::to_path_buf).ok_or("a package folder");
    let folders = [
        holds(embeds.files(Device::Gpu).graph)?,
        holds(reading.package.files(Device::Gpu).decoder)?,
        holds(describing.package.files(Device::Gpu).decoder)?,
    ];
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    for package in folders {
        let built = engine(&package, &builder)?.folder;
        let (clock, files) = (Stepping::default(), disk());
        let opening = Deadline::within(&clock, Duration::from_secs(60));
        let free = || Ok(8 << 30);
        let trial = PackageTrial {
            runtime: runtime()?,
            files: &files,
            clock: &clock,
            free: &free,
            package: &package,
            engine: &built,
            opening,
        };
        let refused = trial.note(&mut io::sink()).map_err(|fault| fault.to_string());
        assert_eq!(refused, Err(NO_ENGINES_HERE.to_owned()));
        assert!(!built.join("trial.json").exists());
        fs::remove_file(built.join("engine.json"))?;
        let unsized_now = trial.note(&mut io::sink()).map_err(|fault| fault.to_string());
        assert_eq!(unsized_now, Err(UNRECORDED.to_owned()));
    }
    Ok(())
}

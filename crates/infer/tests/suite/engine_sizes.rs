use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use sift_core::time::Clock;
use sift_infer::engine_sizes::{EngineBench, GpuBench, Ladder};
use sift_infer::pack::{PackFault, engine, engine_at};
use sift_infer::room::GpuAsked;
use sift_infer::trial::TrialFault;
use sift_model::formula::Purpose;
use sift_model::package::Device;
use sift_model::rung::Rung;
use sift_model::trial::{EngineTrial, TRIAL_RECORD};
use sift_start::{Prober, SEARCH_PATH, StartFault};
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::{Memory, refuse_a_removal};
use sift_testkit::programs::standing_in;
use sift_testkit::tiny::TinyModel;

use crate::Tested;
use crate::describing_model::describer_bench;
use crate::engine::compile;
use crate::reading_decoder::bench;
use crate::rig::runtime_folder;
use crate::routes::TENSORRT_PROVIDER;

const TOKENS: u32 = 4_096;
const PLENTY: u64 = 24 << 30;

struct BenchFake {
    free: u64,
    speeds: RefCell<VecDeque<u32>>,
    built: RefCell<Vec<u32>>,
    files: Memory,
}

impl BenchFake {
    fn new(free: u64, speeds: &[u32]) -> Self {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let files = Memory::from(clock);
        Self { free, speeds: RefCell::new(speeds.iter().copied().collect()), built: RefCell::default(), files }
    }

    fn climbed(&self, kind: Purpose) -> (String, Result<(), String>) {
        let mut shown = Vec::new();
        let ladder = Ladder { kind, tokens: TOKENS, files: &self.files, bench: self };
        let climbed = ladder.climb(&mut shown).map_err(|fault| fault.to_string());
        (String::from_utf8_lossy(&shown).into_owned(), climbed)
    }
}

fn folder(rows: u32) -> PathBuf {
    Path::new("engines").join(format!("{rows}-rows"))
}

impl EngineBench for BenchFake {
    fn free(&self) -> Result<u64, StartFault> {
        if self.free == 0 { Err(StartFault::Late) } else { Ok(self.free) }
    }

    fn build(&self, rows: u32) -> Result<PathBuf, PackFault> {
        self.built.borrow_mut().push(rows);
        self.files.erase(&folder(rows))?;
        self.files.write(&folder(rows).join("engine.plan"), b"a plan")?;
        self.files.write(&folder(rows).join(TRIAL_RECORD), b"of an engine before")?;
        Ok(folder(rows))
    }

    fn tried(&self, _engine: &Path) -> Result<EngineTrial, TrialFault> {
        let speed = self.speeds.borrow_mut().pop_front().ok_or(TrialFault::Unended(None))?;
        Ok(EngineTrial { mebibytes: 1_024, tokens_a_second: speed })
    }
}

fn line(rows: u32, speed: u32) -> String {
    format!("{rows} rows: 1.1 GB of the GPU's memory, {speed} tokens a second\n")
}

#[test]
fn engines_are_built_from_few_rows_to_the_usual_size_and_each_is_said_with_what_it_holds_and_its_speed() {
    let bench = BenchFake::new(PLENTY, &[361, 448, 440, 493]);
    let (shown, climbed) = bench.climbed(Purpose::Embedding);
    assert_eq!(climbed, Ok(()));
    assert_eq!(shown, [line(4, 361), line(8, 448), line(16, 440), line(32, 493)].concat());
    assert_eq!(*bench.built.borrow(), [4, 8, 16, 32]);
    let ranking = BenchFake::new(PLENTY, &[900]);
    assert_eq!(ranking.climbed(Purpose::Ranking).0, line(20, 900));
    assert_eq!(*ranking.built.borrow(), [20]);
}

#[test]
fn the_climb_ends_before_the_first_size_the_gpu_has_no_room_for() -> Tested {
    let least = |rows: u32| Rung { rows, tokens: TOKENS }.needs(Purpose::Embedding).saturating_add(1 << 30);
    let bench = BenchFake::new(least(16).saturating_sub(1), &[361, 448]);
    let (shown, climbed) = bench.climbed(Purpose::Embedding);
    assert_eq!(climbed, Ok(()));
    let misfit = Rung { rows: 16, tokens: TOKENS }.fits(Purpose::Embedding, bench.free).err().ok_or("a misfit")?;
    assert_eq!(shown, format!("{}{}16 rows: not built, since {misfit}\n", line(4, 361), line(8, 448)));
    assert_eq!(*bench.built.borrow(), [4, 8]);
    let full = BenchFake::new(least(4).saturating_sub(1), &[]);
    let (silent, refused) = full.climbed(Purpose::Embedding);
    let said = refused.err().unwrap_or_default();
    assert_eq!((silent.as_str(), full.built.borrow().len()), ("", 0));
    assert!(said.starts_with("no engine fits this GPU now: of the smallest one, it needs 1.8 GB"), "{said}");
    Ok(())
}

#[test]
fn an_engine_that_runs_far_slower_than_a_smaller_one_is_built_once_more_and_removed_if_it_stays_slow() -> Tested {
    let mended = BenchFake::new(PLENTY, &[400, 299, 300, 500, 600]);
    let (shown, climbed) = mended.climbed(Purpose::Embedding);
    assert_eq!(climbed, Ok(()));
    assert_eq!(shown, [line(4, 400), line(8, 300), line(16, 500), line(32, 600)].concat());
    assert_eq!(*mended.built.borrow(), [4, 8, 8, 16, 32]);
    let sinking = BenchFake::new(PLENTY, &[400, 320, 299, 299]);
    assert!(sinking.climbed(Purpose::Embedding).0.starts_with(&[line(4, 400), line(8, 320)].concat()));
    assert_eq!(*sinking.built.borrow(), [4, 8, 16, 16]);
    let slow = BenchFake::new(PLENTY, &[400, 450, 100, 110]);
    let (told, ended) = slow.climbed(Purpose::Embedding);
    assert_eq!(ended, Ok(()));
    let removed =
        "16 rows: built twice and removed, since it ran far slower than a smaller one; no larger size was tried\n";
    assert_eq!(told, format!("{}{}{removed}", line(4, 400), line(8, 450)));
    assert_eq!(slow.files.list(&folder(16))?, Vec::<String>::new());
    assert_eq!(slow.files.list(&folder(8))?, ["engine.plan"]);
    Ok(())
}

#[test]
fn a_driver_that_does_not_answer_and_a_trial_that_fails_end_the_climb_with_their_reason() {
    let said = |bench: &BenchFake| bench.climbed(Purpose::Embedding).1.err();
    let mute = "the driver does not say how much of the GPU's memory is free: it did not end in time";
    assert_eq!(said(&BenchFake::new(0, &[])).as_deref(), Some(mute));
    let untried = said(&BenchFake::new(PLENTY, &[361])).unwrap_or_default();
    assert_eq!(untried, "the trial of the engine was cut off");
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
fn a_climb_that_cannot_build_remove_or_tell_ends_with_that_reason() {
    let climbed = |bench: &BenchFake, shown: &mut dyn io::Write| {
        let ladder = Ladder { kind: Purpose::Embedding, tokens: TOKENS, files: &bench.files, bench };
        ladder.climb(shown).map_err(|fault| fault.to_string())
    };
    let told = BenchFake::new(PLENTY, &[361]);
    let untold = format!("what was built cannot be told: {}", io::Error::from(io::ErrorKind::BrokenPipe));
    assert_eq!(climbed(&told, &mut Unwritable), Err(untold));
    let kept = BenchFake::new(PLENTY, &[361]);
    refuse_a_removal(&kept.files.faults, TRIAL_RECORD, Failure::Damaged(folder(4)));
    let unremoved = climbed(&kept, &mut io::sink()).err().unwrap_or_default();
    assert!(unremoved.starts_with("what lies beside an engine from before cannot be removed: "), "{unremoved}");
    let full = BenchFake::new(PLENTY, &[]);
    full.files.faults.refuse_at(1);
    let unbuilt = climbed(&full, &mut io::sink()).err().unwrap_or_default();
    let refused = full.build(4).err().map_or_default(|fault| fault.to_string());
    assert_eq!(refused, "");
    assert!(unbuilt.contains("4-rows"), "{unbuilt}");
}

#[test]
fn the_climb_asks_the_driver_calls_the_builder_and_starts_a_program_of_its_own_for_each_trial() -> Tested {
    let package = crate::recorded::made_in(TinyModel::Qwen3, 512)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let driver = standing_in(tools.path(), "driver", "24000, GPU-1a2b", 0)?;
    let record = r#"{"mebibytes":1024,"tokens_a_second":361}"#;
    let heard = tools.path().join("heard.txt");
    let at = heard.display();
    let hearing =
        if cfg!(windows) { format!("%*>{at}&echo {record}") } else { format!("'\"$*\">{at}; echo '{record}") };
    let trying = standing_in(tools.path(), "trying", &hearing, 0)?;
    let builder = compile(tools.path(), "ok")?;
    let drivers = vec![Prober { program: driver, hosted: false }];
    let (gpu, clock) = (GpuAsked { drivers, visible: None, ordered: false }, SystemClock::default());
    let (runtime, libraries) = (Some(Path::new("own")), Some(Path::new("route")));
    let bench =
        GpuBench { gpu: &gpu, builder: &builder, package: &folder, trying: &trying, runtime, libraries, clock: &clock };
    let shared: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(shared);
    let mut shown = Vec::new();
    Ladder { kind: Purpose::Embedding, tokens: 512, files: &files, bench: &bench }.climb(&mut shown)?;
    assert_eq!(String::from_utf8_lossy(&shown), [4, 8, 16, 32].map(|rows| line(rows, 361)).concat());
    let last = engine_at(&folder, &builder, 32)?.folder;
    let wanted =
        format!("--runtime own --libraries route trial --package {} --engine {}", folder.display(), last.display());
    assert_eq!(fs::read_to_string(&heard)?.trim(), wanted);
    Ok(())
}

fn run(arguments: &[&OsStr], searched: &Path) -> Result<(String, String, Option<i32>), Box<dyn std::error::Error>> {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    command.arg("--runtime").arg(runtime_folder()?).arg("--libraries").arg(searched).args(arguments);
    let ran = command.env(SEARCH_PATH, searched).env("CUDA_VISIBLE_DEVICES", "-1").stdin(Stdio::null()).output()?;
    let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    Ok((text(&ran.stdout), text(&ran.stderr), ran.status.code()))
}

#[test]
fn a_trial_or_a_climb_on_a_machine_that_cannot_run_the_engine_ends_with_the_reason_and_notes_nothing() -> Tested {
    let package = crate::recorded::made_in(TinyModel::Qwen3, 512)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let engine = engine_at(&folder, &builder, 4)?.folder;
    let [from, by, at] = [folder.as_os_str(), builder.as_os_str(), engine.as_os_str()];
    let trial = [OsStr::new("trial"), OsStr::new("--package"), from, OsStr::new("--engine"), at];
    let climb = ["engine", "--fit", "--package"].map(OsStr::new).into_iter();
    let climb: Vec<&OsStr> = climb.chain([from, OsStr::new("--builder"), by]).collect();
    let advice = "cannot be loaded: it is not there: `sift setup` brings the libraries of a route";
    let blind = "sift-model: the driver does not say how much of the GPU's memory is free: `CUDA_VISIBLE_DEVICES` \
                 shows the runtime no GPU\n";
    let on_output = |asked: &[&OsStr], reason: &str| {
        let builds = asked.first() == Some(&OsStr::new("engine"));
        if builds { reason.replacen("sift-model: ", "", 1) } else { String::new() }
    };
    for asked in [trial.as_slice(), climb.as_slice()] {
        let (shown, absent, code) = run(asked, tools.path())?;
        assert!(absent.contains(advice), "{absent}");
        assert_eq!((shown, code), (on_output(asked, &absent), Some(1)));
    }
    fs::write(tools.path().join(TENSORRT_PROVIDER), b"no library")?;
    for asked in [trial.as_slice(), climb.as_slice()] {
        assert_eq!(run(asked, tools.path())?, (on_output(asked, blind), blind.to_owned(), Some(1)));
    }
    assert!(!engine.join(TRIAL_RECORD).exists());
    let (_, said, _) =
        run(&[OsStr::new("--package"), from, OsStr::new("--device"), OsStr::new("tensorrt")], tools.path())?;
    let all = "sift-model: every size of the engine is tried, since the driver does not say what memory is free: \
               `CUDA_VISIBLE_DEVICES` shows the runtime no GPU\n";
    assert!(said.starts_with(all), "{said}");
    Ok(())
}

#[test]
fn a_trial_of_a_reader_s_engines_asks_the_gpu_first_and_misses_none_of_its_parts() -> Tested {
    let (reading, describing) = (bench()?, describer_bench()?);
    let packages = [reading.package.files(Device::Gpu).decoder, describing.package.files(Device::Gpu).decoder];
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    fs::write(tools.path().join(TENSORRT_PROVIDER), b"no library")?;
    for decoder in packages {
        let folder = decoder.parent().and_then(Path::parent).ok_or("a package folder")?;
        let built = engine(folder, &builder)?.folder;
        let asked = ["trial", "--package"].map(OsStr::new).into_iter();
        let asked: Vec<&OsStr> = asked.chain([folder.as_os_str(), OsStr::new("--engine"), built.as_os_str()]).collect();
        let (_, blind, code) = run(&asked, tools.path())?;
        assert!(blind.contains("`CUDA_VISIBLE_DEVICES` shows the runtime no GPU") && code == Some(1), "{blind}");
        fs::remove_file(built.join("fold").join("engine.plan"))?;
        let (_, lacking, _) = run(&asked, tools.path())?;
        assert!(lacking.contains("engine.plan"), "{lacking}");
        assert!(!built.join(TRIAL_RECORD).exists());
    }
    Ok(())
}

#[test]
fn an_engine_that_is_built_anew_loses_what_the_one_before_it_was_measured_at() -> Tested {
    let package = crate::recorded::made_in(TinyModel::Qwen3, 512)?;
    let folder = package.output.path().join(package.package.name().to_string());
    let tools = tempfile::tempdir()?;
    let builder = compile(tools.path(), "ok")?;
    let record = engine_at(&folder, &builder, 4)?.folder.join(TRIAL_RECORD);
    fs::write(&record, "of an engine before")?;
    let asked = ["engine", "--rows", "4", "--package"].map(OsStr::new).into_iter();
    let asked: Vec<&OsStr> = asked.chain([folder.as_os_str(), OsStr::new("--builder"), builder.as_os_str()]).collect();
    let mut command = Command::new(env!("CARGO_BIN_EXE_sift-model"));
    let built = command.args(asked).output()?;
    assert_eq!(built.status.code(), Some(0), "{}", String::from_utf8_lossy(&built.stderr));
    assert!(!record.exists());
    Ok(())
}

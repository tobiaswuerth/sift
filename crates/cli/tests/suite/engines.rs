use std::cell::RefCell;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf, absolute};
use std::sync::Arc;

use serde_json::{Value, from_str, json};
use sift_cli::arguments::Elsewhere;
use sift_cli::engines::{EngineAsked, EngineMaker, TrialAsked, TrialRun, TrialRunner, found_builder, run_builder};
use sift_cli::models::choose_reader;
use sift_cli::watching::Look;
use sift_core::time::{Clock, Deadline};
use sift_engine::changes::change;
use sift_engine::config::ModelChoice;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_model::gpu::Gpu;
use sift_model::libraries::ModelRoute;
use sift_model::package::Trust;
use sift_model::reading_folder::ReadingFolder;
use sift_model::supplied::folders;
use sift_store::clock::SystemClock;
use sift_store::disk::Disk;
use sift_store::files::Files;
use sift_testkit::clock::Still;
use sift_testkit::memory::Memory;
use sift_testkit::programs::standing_in;
use sift_testkit::reading_models::{describer_stub, lay_stubs, lines_stub};
use tempfile::TempDir;

use crate::rig::{Tested, at, json, refused, sandbox, sift, text, worker};
use crate::wizard::Broken;

const DEVICE: &str = "NVIDIA GeForce RTX 4090";
const HERE: &str = "nvidia-geforce-rtx-4090-10.16.1";
const ELSEWHERE: &str = "nvidia-geforce-rtx-3060-10.16.1";
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(30);

struct Bench {
    _place: TempDir,
    home: Home,
    files: Arc<Memory>,
    folder: PathBuf,
    asked: RefCell<Vec<PathBuf>>,
    measured: RefCell<Vec<PathBuf>>,
    said: Vec<u8>,
}

struct Lacking {
    gpu: bool,
    builder: bool,
    broken: Option<usize>,
    restless: Option<&'static str>,
}

const WHOLE: Lacking = Lacking { gpu: false, builder: false, broken: None, restless: None };

struct FakeTrial<'a> {
    measured: &'a RefCell<Vec<PathBuf>>,
    files: &'a Memory,
    restless: Option<&'static str>,
}

impl TrialRun for FakeTrial<'_> {
    fn run(&self, asked: &TrialAsked<'_>) -> Result<(), Fault> {
        self.measured.borrow_mut().push(asked.engine.to_owned());
        if let Some(why) = self.restless {
            return Err(Fault::Failed(why.to_owned()));
        }
        Ok(self.files.write(&asked.engine.join("trial.json"), b"{}")?)
    }
}

fn gpu() -> Gpu {
    let (name, driver, generation) = (DEVICE.to_owned(), "580.88".to_owned(), "sm89".to_owned());
    Gpu { name, driver, memory: 24 << 30, generation, hosted: false }
}

fn record(package: &Path, built: &str) -> PathBuf {
    package.join("engines").join(built).join("8x4096").join("engine.json")
}

impl Bench {
    fn on(route: ModelRoute) -> Result<Self, Box<dyn Error>> {
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let files = Arc::new(Memory::from(Arc::clone(&clock)));
        let (place, held) = (tempfile::tempdir()?, Arc::<Memory>::clone(&files));
        let folder = place.path().join("reading");
        lay_stubs(files.as_ref(), &folder, "one")?;
        lines_stub(files.as_ref(), &folder, "one")?;
        let home = Home::new(&place.path().join("home"), held, clock);
        change(&home, |config| {
            config.route = Some(route);
            Ok(())
        })?;
        let (asked, measured) = (RefCell::default(), RefCell::default());
        Ok(Self { _place: place, home, files, folder, asked, measured, said: Vec::new() })
    }

    fn model(&self) -> Result<ReadingFolder, Box<dyn Error>> {
        let deadline = Deadline::within(self.home.clock.as_ref(), PATIENCE);
        Ok(ReadingFolder::open(self.files.as_ref(), &self.folder, Trust::Name, deadline)?)
    }

    fn set(&mut self, elsewhere: Elsewhere, lacking: &Lacking) -> Result<Value, Fault> {
        let Self { home, files, folder, asked, measured, said, .. } = self;
        let build = |engine: &EngineAsked<'_>| {
            assert_eq!(engine.builder, Path::new("trtexec"));
            asked.borrow_mut().push(engine.package.to_owned());
            if lacking.broken == Some(asked.borrow().len()) {
                return Err(Fault::Failed("the builder `trtexec` failed with exit code 7".to_owned()));
            }
            Ok(files.write(&record(engine.package, HERE), b"{}")?)
        };
        let measure = FakeTrial { measured, files: files.as_ref(), restless: lacking.restless };
        let absent = |what: &str| Fault::Refused(format!("there is no {what}"));
        let mut maker = EngineMaker {
            probe: &|| if lacking.gpu { Err(absent("GPU")) } else { Ok(gpu()) },
            builder: &|| if lacking.builder { Err(absent("builder")) } else { Ok(PathBuf::from("trtexec")) },
            build: &build,
            measure: &measure,
            look: Look { said, every: None },
        };
        let told = choose_reader(home, Some(folder.clone()), elsewhere, &mut maker)?;
        from_str(&told).map_err(Fault::failed)
    }

    fn shown(&self) -> String {
        String::from_utf8_lossy(&self.said).into_owned()
    }
}

#[test]
fn a_reading_folder_gets_the_engines_it_lacks_for_this_gpu_one_after_the_other_and_in_view() -> Tested {
    let mut bench = Bench::on(ModelRoute::TensorRt)?;
    let model = bench.model()?;
    bench.files.write(&record(model.layout(), HERE), b"{}")?;
    bench.files.write(&record(model.reader(), ELSEWHERE), b"{}")?;
    bench.files.write(&record(model.reader(), HERE).with_file_name("engine.plan"), b"half")?;
    let told = bench.set(Elsewhere::default(), &WHOLE)?;
    let lines = model.lines().ok_or("a line model")?;
    assert_eq!(*bench.asked.borrow(), [model.reader(), lines]);
    let steps = ["reading", "lines"].map(|kind| {
        format!("Building the engine of the {kind} package for the NVIDIA GeForce RTX 4090\n  built in 1 s\n")
    });
    let measuring = ["reading", "layout", "lines"]
        .map(|kind| format!("Measuring what the engine of the {kind} package holds of the GPU's memory\n  measured\n"));
    let shown = format!("{}{}", steps.concat(), measuring.concat());
    assert_eq!(bench.shown(), shown);
    let sets =
        [model.reader(), model.layout(), lines].map(|package| record(package, HERE).parent().map(Path::to_owned));
    assert_eq!(bench.measured.borrow().iter().cloned().map(Some).collect::<Vec<_>>(), sets);
    let folder = bench.folder.to_string_lossy().into_owned();
    let engines = "2 built, 1 there before, 3 measured";
    assert_eq!(told, json!({ "reader": folder, "worker": null, "engines": engines }));
    assert_eq!(bench.home.read()?.reader, ModelChoice::Package(bench.folder.clone()));
    let idle = Lacking { builder: true, ..WHOLE };
    assert_eq!(at(&bench.set(Elsewhere::default(), &idle)?, "/engines"), json!("0 built, 3 there before"));
    assert_eq!((bench.asked.borrow().len(), bench.measured.borrow().len(), bench.shown()), (2, 3, shown));
    Ok(())
}

#[test]
fn a_measurement_that_fails_is_said_with_its_reason_and_the_folder_is_set_all_the_same() -> Tested {
    let mut bench = Bench::on(ModelRoute::TensorRt)?;
    let moved = Some("the free memory moved while it was measured");
    let told = bench.set(Elsewhere::default(), &Lacking { restless: moved, ..WHOLE })?;
    assert_eq!(at(&told, "/engines"), json!("3 built, 0 there before"));
    let unsure = "  not measured, and other models on this GPU may then take its room: the free memory moved while \
                  it was measured\n";
    assert!(bench.shown().ends_with(unsure), "{}", bench.shown());
    assert_eq!(bench.home.read()?.reader, ModelChoice::Package(bench.folder.clone()));
    let again = bench.set(Elsewhere::default(), &WHOLE)?;
    assert_eq!(at(&again, "/engines"), json!("0 built, 3 there before, 3 measured"));
    assert_eq!((bench.asked.borrow().len(), bench.measured.borrow().len()), (3, 6));
    Ok(())
}

#[test]
fn a_model_that_describes_pictures_gets_its_engine_like_the_others() -> Tested {
    let mut bench = Bench::on(ModelRoute::TensorRt)?;
    describer_stub(bench.files.as_ref(), &bench.folder, "one")?;
    let model = bench.model()?;
    for package in [model.reader(), model.layout()] {
        bench.files.write(&record(package, HERE), b"{}")?;
    }
    let told = bench.set(Elsewhere::default(), &WHOLE)?;
    let [lines, describer] = [model.lines(), model.describer()].map(|package| package.map(Path::to_owned));
    let expected = [lines.ok_or("a line model")?, describer.ok_or("a describing model")?];
    assert_eq!((*bench.asked.borrow()).as_slice(), expected);
    assert!(bench.shown().contains("Building the engine of the describing package for the NVIDIA GeForce RTX 4090"));
    assert_eq!(at(&told, "/engines"), json!("2 built, 2 there before, 4 measured"));
    let kinds = ["reading", "layout", "lines", "describing"]
        .map(|kind| format!("Measuring what the engine of the {kind} package holds"));
    assert!(kinds.iter().all(|line| bench.shown().contains(line)), "{}", bench.shown());
    Ok(())
}

#[test]
fn a_build_that_fails_names_its_package_and_what_was_said_and_sets_nothing() -> Tested {
    let mut bench = Bench::on(ModelRoute::TensorRt)?;
    let model = bench.model()?;
    let fault = bench.set(Elsewhere::default(), &Lacking { broken: Some(2), ..WHOLE });
    let layout = model.layout().display();
    let said = format!(
        "the engine of the layout package {layout} was not built, and nothing was set: the builder `trtexec` failed with exit code 7"
    );
    assert_eq!(fault, Err(Fault::Failed(said)));
    assert_eq!((bench.asked.borrow().len(), bench.home.read()?.reader), (2, ModelChoice::Open));
    assert_eq!(bench.measured.borrow().len(), 0);
    let told = bench.set(Elsewhere::default(), &WHOLE)?;
    assert_eq!(at(&told, "/engines"), json!("2 built, 1 there before, 3 measured"));
    Ok(())
}

#[test]
fn a_reading_folder_is_not_set_where_what_is_built_cannot_be_said() -> Tested {
    let bench = Bench::on(ModelRoute::TensorRt)?;
    let mut maker = EngineMaker {
        probe: &|| Ok(gpu()),
        builder: &|| Ok(PathBuf::from("trtexec")),
        build: &|_| Err(Fault::Failed("nothing is built that was not said".to_owned())),
        measure: &FakeTrial { measured: &bench.measured, files: bench.files.as_ref(), restless: None },
        look: Look { said: &mut Broken, every: None },
    };
    let ended = choose_reader(&bench.home, Some(bench.folder.clone()), Elsewhere::default(), &mut maker);
    let why = "what sift has to say could not be written: ";
    assert!(matches!(&ended, Err(Fault::Failed(reason)) if reason.starts_with(why)), "{ended:?}");
    assert_eq!(bench.home.read()?.reader, ModelChoice::Open);
    Ok(())
}

#[test]
fn a_reading_folder_is_not_set_on_tensorrt_without_a_gpu_or_a_builder() -> Tested {
    let mut bench = Bench::on(ModelRoute::TensorRt)?;
    for (lacking, what) in [(Lacking { gpu: true, ..WHOLE }, "GPU"), (Lacking { builder: true, ..WHOLE }, "builder")] {
        assert_eq!(bench.set(Elsewhere::default(), &lacking), Err(Fault::Refused(format!("there is no {what}"))));
    }
    assert_eq!((bench.asked.borrow().len(), bench.home.read()?.reader), (0, ModelChoice::Open));
    Ok(())
}

#[test]
fn no_engine_is_built_on_another_route_nor_for_a_worker_on_another_machine() -> Tested {
    let far = Some("tok@models.example.org:7000".to_owned());
    let nothing = Lacking { gpu: true, builder: true, broken: Some(1), restless: Some("nothing is measured here") };
    for (route, machine) in [(ModelRoute::Cpu, None), (ModelRoute::Rtx, None), (ModelRoute::TensorRt, far)] {
        let mut bench = Bench::on(route)?;
        let told = bench.set(Elsewhere { worker: machine, certificate: None }, &nothing)?;
        assert_eq!(told.get("engines"), None);
        assert_eq!((bench.asked.borrow().len(), bench.shown()), (0, String::new()));
        assert_eq!(bench.home.read()?.reader, ModelChoice::Package(bench.folder.clone()));
    }
    Ok(())
}

#[test]
fn the_builder_is_the_one_named_or_the_one_beside_the_libraries_or_the_first_on_the_search_path() -> Tested {
    let place = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let home = Home::new(place.path(), Arc::new(Disk::from(Arc::clone(&clock))), clock);
    let program = format!("trtexec{}", std::env::consts::EXE_SUFFIX);
    let searched = ["one", "two"].map(|name| place.path().join(name));
    let none = found_builder(&home, None, &searched).err().ok_or("a refusal")?.to_string();
    assert!(none.ends_with("name the program `trtexec` of TensorRT with `--builder FILE`"), "{none}");
    let lay = |folder: &Path| {
        fs::create_dir_all(folder)?;
        fs::write(folder.join(&program), "a program")
    };
    let [_, second] = &searched;
    lay(second)?;
    assert_eq!(found_builder(&home, None, &searched), Ok(second.join(&program)));
    let supplied = folders(ModelRoute::TensorRt).into_iter().next().ok_or("a folder of libraries")?;
    let beside = place.path().join("runtimes").join(supplied);
    lay(&beside)?;
    assert_eq!(found_builder(&home, None, &searched), Ok(beside.join(&program)));
    assert_eq!(found_builder(&home, Some(Path::new("mine")), &searched), Ok(absolute("mine")?));
    Ok(())
}

#[test]
fn what_the_builder_says_reaches_the_caller_through_the_worker_program() -> Tested {
    let place = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let files = Disk::from(Arc::clone(&clock));
    lay_stubs(&files, place.path(), "one")?;
    let deadline = Deadline::within(clock.as_ref(), PATIENCE);
    let model = ReadingFolder::open(&files, place.path(), Trust::Name, deadline)?;
    let builder = standing_in(place.path(), "builder", "no memory is left", 7)?;
    let asked = EngineAsked { package: model.layout(), builder: &builder };
    let failed = run_builder(&worker()?, &asked, clock.as_ref()).err().ok_or("a failure")?.to_string();
    assert!(failed.contains("failed with exit code 7") && failed.contains("no memory is left"), "{failed}");
    let built = standing_in(place.path(), "worker", "the folder of the engine", 0)?;
    assert_eq!(run_builder(&built, &asked, clock.as_ref()), Ok(()));
    let absent = run_builder(&place.path().join("no-program"), &asked, clock.as_ref());
    assert!(matches!(absent, Err(Fault::Failed(_))), "{absent:?}");
    Ok(())
}

#[test]
fn a_measurement_asks_the_worker_program_for_a_trial_with_the_folders_of_this_home_s_route() -> Tested {
    let place = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let at_home = |folder: &Path| Home::new(folder, Arc::new(Disk::from(Arc::clone(&clock))), Arc::clone(&clock));
    let (package, engine) = (place.path().join("a-package"), place.path().join("a-set"));
    let asked = TrialAsked { package: &package, engine: &engine };
    let supplied = folders(ModelRoute::TensorRt).into_iter().next().ok_or("a folder of libraries")?;
    let (bare, parted) = (at_home(&place.path().join("bare")), if cfg!(windows) { "two;parts" } else { "two:parts" });
    let fine = standing_in(place.path(), "worker", "a note was written", 0)?;
    assert_eq!(TrialRunner { program: &fine, home: &bare, searched: None }.run(&asked), Ok(()));
    let home = at_home(&place.path().join("home"));
    fs::create_dir_all(home.folder.join("runtimes").join(&supplied))?;
    let program = worker()?;
    let failed = TrialRunner { program: &program, home: &home, searched: None }.run(&asked);
    let failed = failed.err().ok_or("a failure")?.to_string();
    assert!(failed.contains(&supplied), "{failed}");
    let odd = at_home(&place.path().join(parted));
    fs::create_dir_all(odd.folder.join("runtimes").join(&supplied))?;
    let unsought = TrialRunner { program: &fine, home: &odd, searched: None }.run(&asked);
    assert!(matches!(&unsought, Err(Fault::Failed(why)) if why.contains(parted)), "{unsought:?}");
    Ok(())
}

#[test]
fn the_command_sets_no_reader_on_tensorrt_that_could_not_be_made_ready() -> Tested {
    let kit = sandbox()?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let folder = kit.root.join("reader");
    lay_stubs(&Disk::from(clock), &folder, "one")?;
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.toml"), "[runtime]\ndevice = \"tensorrt\"\n")?;
    let absent = text(&kit.root.join("no-builder"));
    let given = ["reader", &text(&folder), "--builder", &absent];
    assert_eq!(refused(&sift(&kit.home, &given)?).0, Some(1));
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/reader"), json!("none"));
    let both = [given.as_slice(), &["--worker", "tok@127.0.0.1:7000"]].concat();
    assert_eq!(refused(&sift(&kit.home, &both)?).0, Some(2));
    Ok(())
}

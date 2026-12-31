use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use sift_agent::greeting::{FilesNews, FilesTold, PackageLocator, Vicinity};
use sift_agent::machine::FilesArrived;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::time::Clock;
use sift_engine::home::Home;
use sift_engine::starter::Starter;
use sift_fetch::transport::{Arrival, Download, Hurdle, Transport, Unreached};
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::RECIPE_FILE;
use sift_model::offered::{FilePin, Provided};
use sift_proto::asks::PackageAt;
use sift_proto::worker::ModelKind;
use sift_sched::pool::Task;
use sift_serve::agent::shelf::{MOST_FETCHES, ShelfDial, ShelfMade, package_places};
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::depot::Depot;
use sift_testkit::reading_models::{describer_stub, layout_stub, lines_stub, reader_stub};
use sift_testkit::tiny::{TinyModel, packaged};
use tempfile::TempDir;

use crate::rig::Tested;

const NAME: &str = "tiny";
const ELSEWHERE: &str = "/elsewhere";
const FETCHES_AT_ONCE: u64 = 16;

type Lines = Arc<Mutex<Vec<String>>>;

#[derive(Clone, Default)]
struct Waiting(Arc<Mutex<Vec<Task>>>);

impl Waiting {
    fn starter(&self) -> Starter {
        let tasks = Arc::clone(&self.0);
        Arc::new(move |name, task| {
            assert_eq!(name, "sift-agent-fetch");
            locked(&tasks).push(task);
            Ok(())
        })
    }

    fn run(&self) -> usize {
        let tasks = std::mem::take(&mut *locked(&self.0));
        tasks.into_iter().map(|task| task()).count()
    }
}

struct Bench {
    places: PackageLocator,
    folder: PathBuf,
    said: Lines,
    news: Lines,
    dir: TempDir,
}

fn bench(entries: &[Provided], dial: ShelfDial, spawn: Starter) -> Result<Bench, Box<dyn std::error::Error>> {
    let dir = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let folder = dir.path().join("packages");
    let home = Home::new(&dir.path().join("agent"), Arc::new(Disk::from(Arc::clone(&clock))), clock);
    let said = Lines::default();
    let heard = Arc::clone(&said);
    let places = package_places(ShelfMade {
        home,
        folder: folder.clone(),
        entries: entries.to_vec().leak(),
        dial,
        spawn,
        told: Arc::new(move |news| locked(&heard).push(news.to_string())),
    });
    Ok(Bench { places, folder, said, news: Lines::default(), dir })
}

impl Bench {
    fn asks(&self, caller: Vicinity, hash: ContentHash) -> Option<String> {
        let news = Arc::clone(&self.news);
        let files: FilesTold = Arc::new(move |told| {
            locked(&news).push(match told {
                FilesNews::Coming { package, folder } => format!("coming {package} {folder}"),
                FilesNews::Arriving { package, arrived: FilesArrived { held, length } } => {
                    format!("arriving {package} {held} of {length}")
                }
                FilesNews::Brought { package, failed: None } => format!("brought {package}"),
                FilesNews::Brought { package, failed: Some(why) } => format!("failed {package} {why}"),
            });
        });
        let told = PackageAt { hash, kind: ModelKind::Embedding, folder: ELSEWHERE.to_owned() };
        (self.places)(caller, told, files).map(|package| package.folder)
    }

    fn place(&self, hash: ContentHash) -> String {
        self.folder.join(hash.to_string()).to_string_lossy().into_owned()
    }

    fn coming(&self, hash: ContentHash) -> String {
        format!("coming {hash} {}", self.place(hash))
    }

    fn begun(&self, name: &str) -> String {
        format!("fetching the files of {name} into {}", self.folder.display())
    }
}

fn undialled() -> Result<Box<dyn Transport>, Unfetched> {
    Err(Unfetched::Rootless("no roots".to_owned()))
}

fn entry(number: u64) -> Provided {
    let hash: &str = ContentHash::of(&number.to_le_bytes()).to_string().leak();
    let pins: &[FilePin] = vec![FilePin { name: RECIPE_FILE, length: 5, hash }].leak();
    Provided {
        name: format!("model-{number}").leak(),
        kind: ModelKind::Embedding,
        hash,
        repository: "example/model",
        revision: "0000000000000000000000000000000000000000",
        licence: "MIT",
        files: pins,
    }
}

fn hash_of(entry: &Provided) -> Result<ContentHash, Box<dyn std::error::Error>> {
    Ok(ContentHash::parsed(entry.hash).ok_or("a hash")?)
}

#[test]
fn a_package_that_a_far_engine_lacks_is_fetched_whole_and_told_and_is_then_found_without_a_fetch() -> Tested {
    let made = tempfile::tempdir()?;
    let package = packaged(made.path(), TinyModel::Qwen3)?;
    let depot = Depot::stocked(&package, NAME, ModelKind::Embedding)?;
    let source = *depot.entry();
    let hash = hash_of(&source)?;
    let dial = move || -> Result<Box<dyn Transport>, Unfetched> {
        let stocked = Depot::stocked(&package, NAME, ModelKind::Embedding);
        Ok(Box::new(stocked.map_err(|error| Unfetched::Rootless(error.to_string()))?))
    };
    let waiting = Waiting::default();
    let bench = bench(&[source], Arc::new(dial), waiting.starter())?;
    assert_eq!(bench.asks(Vicinity::Far, hash), Some(bench.place(hash)));
    assert_eq!(*locked(&bench.news), [bench.coming(hash)]);
    assert_eq!(waiting.run(), 1);
    assert_eq!(*locked(&bench.said), [bench.begun(NAME), format!("the files of {NAME} are here")]);
    let length: u64 = source.files.iter().map(|pin| pin.length).sum();
    let arriving = |held: u64| format!("arriving {hash} {held} of {length}");
    let told = [bench.coming(hash), arriving(0), arriving(length), format!("brought {hash}")];
    assert_eq!(*locked(&bench.news), told);
    for pin in source.files {
        assert_eq!(std::fs::read(bench.folder.join(source.hash).join(pin.name))?, depot.bytes(pin.name)?);
    }
    for caller in [Vicinity::Far, Vicinity::Near] {
        assert_eq!(bench.asks(caller, hash), Some(bench.place(hash)));
    }
    assert_eq!((waiting.run(), locked(&bench.news).len()), (0, 4));
    Ok(())
}

struct Depots(Arc<Vec<Depot>>);

impl Transport for Depots {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        let own = self.0.iter().find(|depot| depot.file(asked.address).is_some());
        let (hurdle, host) = (Hurdle::Network, asked.address.to_owned());
        own.ok_or_else(|| Unreached { hurdle, host, cause: "nobody serves it".to_owned() })?.ask(asked)
    }
}

#[test]
fn the_four_packages_of_a_reading_model_are_fetched_for_a_far_engine_like_any_other() -> Tested {
    let made = tempfile::tempdir()?;
    let clock: Arc<dyn Clock> = Arc::new(Still::default());
    let files = Disk::from(clock);
    let kinds = [ModelKind::Reading, ModelKind::Layout, ModelKind::Lines, ModelKind::Describing];
    let mut depots = Vec::new();
    for (kind, stub) in kinds.into_iter().zip([reader_stub, layout_stub, lines_stub, describer_stub]) {
        depots.push(Depot::stocked(&stub(&files, made.path(), "one")?, &format!("{kind:?}"), kind)?);
    }
    let depots = Arc::new(depots);
    let served = Arc::clone(&depots);
    let dial = move || -> Result<Box<dyn Transport>, Unfetched> { Ok(Box::new(Depots(Arc::clone(&served)))) };
    let waiting = Waiting::default();
    let entries: Vec<Provided> = depots.iter().map(|depot| *depot.entry()).collect();
    let bench = bench(&entries, Arc::new(dial), waiting.starter())?;
    for entry in &entries {
        let hash = hash_of(entry)?;
        assert_eq!(bench.asks(Vicinity::Far, hash), Some(bench.place(hash)));
        assert_eq!(waiting.run(), 1);
        let news = std::mem::take(&mut *locked(&bench.news));
        assert_eq!(news.last(), Some(&format!("brought {hash}")), "{}", entry.name);
        assert_eq!(bench.asks(Vicinity::Near, hash), Some(bench.place(hash)));
    }
    Ok(())
}

#[test]
fn a_fetch_that_fails_or_breaks_is_told_with_its_reason_and_the_next_ask_begins_it_anew() -> Tested {
    let entry = entry(1);
    let hash = hash_of(&entry)?;
    let breaking = || std::panic::resume_unwind(Box::new("the line broke"));
    let dials: [(ShelfDial, String); 2] = [
        (Arc::new(undialled), Unfetched::Rootless("no roots".to_owned()).to_string()),
        (Arc::new(breaking), sift_sched::pool::broke(&"the line broke").to_string()),
    ];
    for (dial, why) in dials {
        let waiting = Waiting::default();
        let bench = bench(&[entry], dial, waiting.starter())?;
        for _ in 0..2 {
            assert_eq!(bench.asks(Vicinity::Far, hash), Some(bench.place(hash)));
            assert_eq!(waiting.run(), 1);
            let said = std::mem::take(&mut *locked(&bench.said));
            assert_eq!(said, [bench.begun("model-1"), format!("the files of model-1 could not be fetched: {why}")]);
            let news = std::mem::take(&mut *locked(&bench.news));
            assert_eq!(news, [bench.coming(hash), format!("failed {hash} {why}")]);
        }
    }
    Ok(())
}

#[test]
fn a_second_ask_while_a_fetch_runs_begins_none_and_one_ask_too_many_at_once_is_not_taken() -> Tested {
    assert_eq!(u64::try_from(MOST_FETCHES), Ok(FETCHES_AT_ONCE));
    let entries: Vec<Provided> = (0..=FETCHES_AT_ONCE).map(entry).collect();
    let waiting = Waiting::default();
    let bench = bench(&entries, Arc::new(undialled), waiting.starter())?;
    let hashes = entries.iter().map(hash_of).collect::<Result<Vec<_>, _>>()?;
    let (last, first) = hashes.split_last().ok_or("a package too many")?;
    for hash in first.iter().chain(first) {
        assert_eq!(bench.asks(Vicinity::Far, *hash), Some(bench.place(*hash)));
    }
    assert_eq!(bench.asks(Vicinity::Far, *last), None);
    let coming: Vec<String> = first.iter().map(|hash| bench.coming(*hash)).collect();
    assert_eq!(*locked(&bench.news), coming);
    assert_eq!(waiting.run(), first.len());
    assert_eq!(bench.asks(Vicinity::Far, *last), Some(bench.place(*last)));
    Ok(())
}

#[test]
fn a_fetch_whose_thread_cannot_be_started_is_told_and_is_no_fetch_that_runs() -> Tested {
    let entry = entry(1);
    let hash = hash_of(&entry)?;
    let refusing: Starter = Arc::new(|_, _| Err(std::io::Error::other("no thread is left")));
    let bench = bench(&[entry], Arc::new(undialled), refusing)?;
    let failed = format!("failed {hash} no thread could be started to fetch them: no thread is left");
    for _ in 0..2 {
        assert_eq!(bench.asks(Vicinity::Far, hash), Some(bench.place(hash)));
        assert_eq!(std::mem::take(&mut *locked(&bench.news)), [bench.coming(hash), failed.clone()]);
    }
    assert_eq!(*locked(&bench.said), Vec::<String>::new());
    Ok(())
}

#[test]
fn a_near_engine_keeps_its_own_folder_and_a_package_laid_by_hand_is_found_by_its_hash() -> Tested {
    let waiting = Waiting::default();
    let bench = bench(&[entry(1)], Arc::new(undialled), waiting.starter())?;
    let (provided, unknown) = (hash_of(&entry(1))?, ContentHash::of(b"a model nobody provides"));
    for hash in [provided, unknown] {
        assert_eq!(bench.asks(Vicinity::Near, hash), Some(ELSEWHERE.to_owned()));
    }
    assert_eq!(bench.asks(Vicinity::Far, unknown), None);
    for hash in [provided, unknown] {
        std::fs::create_dir_all(bench.place(hash))?;
        std::fs::write(bench.dir.path().join(bench.place(hash)).join(RECIPE_FILE), "whole")?;
        assert_eq!(bench.asks(Vicinity::Near, hash), Some(bench.place(hash)));
        assert_eq!(bench.asks(Vicinity::Far, hash), Some(bench.place(hash)));
    }
    assert_eq!((waiting.run(), locked(&bench.news).len()), (0, 0));
    Ok(())
}

#[test]
fn a_fetch_that_brings_nothing_tells_its_share_once_and_then_that_it_failed() -> Tested {
    let made = tempfile::tempdir()?;
    let package = packaged(made.path(), TinyModel::Qwen3)?;
    let source = *Depot::stocked(&package, NAME, ModelKind::Embedding)?.entry();
    let hash = hash_of(&source)?;
    for pin in source.files {
        std::fs::remove_file(package.join(pin.name))?;
    }
    let dial = move || -> Result<Box<dyn Transport>, Unfetched> {
        let emptied = Depot::stocked(&package, NAME, ModelKind::Embedding);
        Ok(Box::new(emptied.map_err(|error| Unfetched::Rootless(error.to_string()))?))
    };
    let waiting = Waiting::default();
    let bench = bench(&[source], Arc::new(dial), waiting.starter())?;
    assert_eq!(bench.asks(Vicinity::Far, hash), Some(bench.place(hash)));
    assert_eq!(waiting.run(), 1);
    let length: u64 = source.files.iter().map(|pin| pin.length).sum();
    let news = locked(&bench.news).clone();
    let [coming, arriving, failed] = news.as_slice() else { return Err(format!("not three: {news:?}").into()) };
    assert_eq!((coming, arriving), (&bench.coming(hash), &format!("arriving {hash} 0 of {length}")));
    assert!(failed.starts_with(&format!("failed {hash} ")), "{failed}");
    Ok(())
}

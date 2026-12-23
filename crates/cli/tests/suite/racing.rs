use std::fs;
use std::io::{self, BufRead, Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use sift_cli::arguments::SetupArguments;
use sift_cli::named::Offering;
use sift_cli::settle::remove;
use sift_cli::setup::{Console, Surroundings, setup};
use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_engine::call::Call;
use sift_engine::changes::change;
use sift_engine::config::{Config, Origin};
use sift_engine::fault::Fault;
use sift_engine::home::{Home, stored_source};
use sift_engine::reply::{Reply, Synced};
use sift_fetch::progress::Silent;
use sift_fetch::unfetched::Unfetched;
use sift_store::disk::Disk;
use sift_store::lock::Lock;
use sift_store::manifest::{FORMAT, Manifest};
use sift_store::publish::publish;
use sift_testkit::clock::{Still, Together, until};
use tempfile::TempDir;

use crate::rig::{Tested, text};

const ROUNDS: usize = 12;
const MORE_THAN_PATIENCE: u64 = 300;
const CHANGING: &str = "sift.toml.lock";

struct Shared {
    folder: TempDir,
    home: Home,
}

fn homed(folder: &Path, clock: Arc<dyn Clock>) -> Home {
    Home::new(&folder.join("home"), Arc::new(Disk::from(Arc::clone(&clock))), clock)
}

fn shared() -> Result<Shared, io::Error> {
    let folder = tempfile::tempdir()?;
    for name in ["ours", "theirs"] {
        fs::create_dir(folder.path().join(name))?;
    }
    let home = homed(folder.path(), Arc::new(Still::default()));
    Ok(Shared { folder, home })
}

impl Shared {
    fn place(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    fn add(&self, name: &str) -> Result<(), Fault> {
        let origin = Origin::Folder(self.place(name));
        change(&self.home, |config| {
            config.collections.insert("notes".to_owned(), origin);
            Ok(())
        })
    }

    fn store(&self, name: &str) -> Tested {
        let source = text(&self.place(name));
        let manifest = Manifest { number: 1, source, format: FORMAT, ..Manifest::default() };
        Ok(publish(self.home.files.as_ref(), &self.home.store("notes"), &manifest)?.settle()?)
    }

    fn stored(&self, name: &str) -> Result<bool, Fault> {
        Ok(stored_source(&self.home, "notes")? == Some(text(&self.place(name))))
    }

    fn flags(&self, name: &str) -> SetupArguments {
        SetupArguments {
            collections: vec![format!("notes={}", text(&self.place(name)))],
            route: Some("cpu".to_owned()),
            model: Some(PathBuf::from("none")),
            ranker: Some(PathBuf::from("none")),
            ..SetupArguments::default()
        }
    }
}

struct Heard {
    ready: Result<bool, Fault>,
    told: String,
}

fn answered(call: &Call) -> Result<Reply, Fault> {
    let Call::Sync(syncing) = call else { return Err(Fault::Failed(format!("asked for {}", call.name()))) };
    let named = |name: &String| Synced { name: name.clone(), added: 1, ..Synced::default() };
    Ok(Reply::Synced(syncing.collections.iter().map(named).collect()))
}

fn heard(home: &Home, flags: &SetupArguments, input: Option<&mut dyn BufRead>) -> Heard {
    let (mut said, mut told) = (Vec::new(), Vec::new());
    let attended = input.is_some();
    let mut silent = Cursor::new("");
    let input = input.unwrap_or(&mut silent);
    let dial = || Err(Unfetched::Rootless("this test dials nobody".to_owned()));
    let offering = Offering { entries: &[], libraries: &[], dial: &dial, onlooker: &mut Silent };
    let console = Console { input, said: &mut said, told: &mut told, attended, invoked: "sift" };
    let probe = &|| Err(Fault::Failed("this test asks for no GPU".to_owned()));
    let around = &mut Surroundings { home, offering, probe, console, asking: &mut answered };
    let ready = setup(around, flags);
    Heard { ready, told: String::from_utf8_lossy(&told).into_owned() }
}

struct Meanwhile<'a> {
    answers: Cursor<String>,
    other: Option<Box<dyn FnOnce() + 'a>>,
}

impl Read for Meanwhile<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.answers.read(buf)
    }
}

impl BufRead for Meanwhile<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if let Some(other) = self.other.take() {
            other();
        }
        self.answers.fill_buf()
    }

    fn consume(&mut self, amount: usize) {
        self.answers.consume(amount);
    }
}

fn while_asked(shared: &Shared, other: Box<dyn FnOnce() + '_>) -> Heard {
    let answers = Cursor::new(format!("{}\nnotes\n\ncpu\nnone\nnone\n", text(&shared.place("ours"))));
    heard(&shared.home, &SetupArguments::default(), Some(&mut Meanwhile { answers, other: Some(other) }))
}

#[test]
fn a_collection_that_another_call_added_while_a_person_was_asked_keeps_its_folder_and_its_store() -> Tested {
    let shared = shared()?;
    let failed = Mutex::new(None);
    let other = || {
        let done = shared.add("theirs").map_err(Into::into).and_then(|()| shared.store("theirs"));
        *locked(&failed) = done.err().map(|error| error.to_string());
    };
    let refused = while_asked(&shared, Box::new(other)).ready;
    assert_eq!(*locked(&failed), None);
    let said = "the collection `notes` holds another folder: point it there with `sift move notes FOLDER`, or pick \
                another name";
    assert_eq!(refused, Err(Fault::Refused(said.to_owned())));
    let theirs = Config {
        collections: [("notes".to_owned(), Origin::Folder(shared.place("theirs")))].into(),
        ..Config::default()
    };
    assert_eq!((shared.home.read()?, shared.stored("theirs")?), (theirs, true));
    Ok(())
}

#[test]
fn a_collection_that_another_call_added_with_the_same_folder_while_a_person_was_asked_is_kept() -> Tested {
    let shared = shared()?;
    let other = || assert_eq!(shared.add("ours"), Ok(()));
    let kept = while_asked(&shared, Box::new(other));
    assert_eq!(kept.ready, Ok(true));
    let source = serde_json::to_string(&text(&shared.place("ours")))?;
    let line = format!("{{\"step\":\"collection\",\"name\":\"notes\",\"source\":{source},\"state\":\"kept\"}}");
    assert_eq!(kept.told.lines().next(), Some(line.as_str()));
    Ok(())
}

#[test]
fn of_two_setups_that_give_one_name_two_folders_at_once_one_is_refused() -> Tested {
    let mut rounds = Vec::new();
    for _ in 0..ROUNDS {
        let shared = shared()?;
        let (barrier, clock) = (Barrier::new(2), Arc::new(Together::of(2)));
        let run = |name: &'static str| {
            let home = homed(shared.folder.path(), Arc::<Together>::clone(&clock));
            barrier.wait();
            let ready = heard(&home, &shared.flags(name), None).ready;
            clock.leave();
            ready
        };
        let ended = std::thread::scope(|scope| {
            [scope.spawn(|| run("ours")), scope.spawn(|| run("theirs"))].map(|running| running.join().ok())
        });
        let held = shared.home.read()?.collections.get("notes").and_then(Origin::folder).map(Path::to_path_buf);
        rounds.push(match ended {
            [Some(Ok(true)), Some(Err(Fault::Refused(_)))] => held == Some(shared.place("ours")),
            [Some(Err(Fault::Refused(_))), Some(Ok(true))] => held == Some(shared.place("theirs")),
            _ => false,
        });
    }
    assert_eq!(rounds, [true; ROUNDS]);
    Ok(())
}

#[test]
fn a_setup_waits_for_the_settings_as_long_as_another_works_on_them() -> Tested {
    let shared = shared()?;
    shared.home.write(&Config::default())?;
    let clock = Arc::new(Together::of(2));
    let home = homed(shared.folder.path(), Arc::<Together>::clone(&clock));
    let changing = Lock::file(&shared.home.folder.join(CHANGING))?;
    let ready = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| heard(&home, &shared.flags("ours"), None).ready);
        until(|| waiting.is_finished() || clock.rests() > MORE_THAN_PATIENCE);
        drop(changing);
        clock.leave();
        waiting.join().ok()
    });
    assert_eq!(ready, Some(Ok(true)));
    Ok(())
}

type Meantime = Box<dyn FnOnce() -> Result<(), Fault> + Send>;

struct Looking {
    still: Still,
    meantime: Mutex<Option<Meantime>>,
    seen: Mutex<Option<Result<(), Fault>>>,
}

impl Looking {
    fn at_first_rest(meantime: Meantime) -> Arc<Self> {
        Arc::new(Self { still: Still::default(), meantime: Mutex::new(Some(meantime)), seen: Mutex::new(None) })
    }
}

impl Clock for Looking {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        let meantime = locked(&self.meantime).take();
        if let Some(meantime) = meantime {
            *locked(&self.seen) = Some(meantime());
        }
        self.still.rest(span);
    }
}

#[test]
fn the_settings_stay_free_while_a_setup_waits_for_an_ending_engine_to_leave_the_home() -> Tested {
    let shared = shared()?;
    shared.store("theirs")?;
    let folder = shared.folder.path().to_owned();
    let other = shared.home.clone();
    let looking = Looking::at_first_rest(Box::new(move || change(&other, |_| Ok(()))));
    let clock: Arc<dyn Clock> = Arc::<Looking>::clone(&looking);
    shared.home.write(&Config::default())?;
    let ending = Lock::hold(&shared.home.folder)?;
    let refused = heard(&homed(&folder, clock), &shared.flags("ours"), None).ready;
    drop(ending);
    let said = "the store of a collection `notes` removed earlier is still held by the running engine: run `sift stop` \
                first, or pick another name";
    assert_eq!((refused, locked(&looking.seen).clone()), (Err(Fault::Refused(said.to_owned())), Some(Ok(()))));
    assert!(shared.stored("theirs")?);
    Ok(())
}

#[test]
fn a_removal_that_waited_for_the_home_leaves_the_store_of_a_name_that_was_added_again_meanwhile() -> Tested {
    let shared = shared()?;
    shared.add("ours")?;
    shared.store("theirs")?;
    let ending = Lock::hold(&shared.home.folder)?;
    let (other, theirs) = (shared.home.clone(), Origin::Folder(shared.place("theirs")));
    let looking = Looking::at_first_rest(Box::new(move || {
        change(&other, |config| Ok(config.collections.insert("notes".to_owned(), theirs)))?;
        drop(ending);
        Ok(())
    }));
    let clock: Arc<dyn Clock> = Arc::<Looking>::clone(&looking);
    let told = remove(&homed(shared.folder.path(), clock), "notes", "not yet")?;
    let told: Value = serde_json::from_str(&told)?;
    let kept = "no: the name was added again meanwhile, and its store is in use";
    assert_eq!(told, json!({"removed": "notes", "store_erased": kept}));
    assert_eq!((locked(&looking.seen).clone(), shared.stored("theirs")?), (Some(Ok(())), true));
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Holding {
    Nothing,
    Home,
}

fn left_behind_while_waiting(engine: Holding) -> Result<Heard, Box<dyn std::error::Error>> {
    let shared = shared()?;
    shared.home.write(&Config::default())?;
    let changing = Lock::file(&shared.home.folder.join(CHANGING))?;
    let (folder, holding) = (shared.home.folder.clone(), Arc::new(Mutex::new(None)));
    let kept = Arc::clone(&holding);
    let shared = Arc::new(shared);
    let other = Arc::clone(&shared);
    let looking = Looking::at_first_rest(Box::new(move || {
        other.store("theirs").map_err(Fault::failed)?;
        *locked(&kept) = (engine == Holding::Home).then(|| Lock::hold(&folder)).transpose()?;
        drop(changing);
        Ok(())
    }));
    let clock: Arc<dyn Clock> = Arc::<Looking>::clone(&looking);
    let told = heard(&homed(shared.folder.path(), clock), &shared.flags("ours"), None);
    assert_eq!((locked(&looking.seen).clone(), shared.stored("theirs")?), (Some(Ok(())), engine == Holding::Home));
    Ok(told)
}

#[test]
fn a_store_left_behind_after_the_look_is_erased_unless_an_engine_holds_it() -> Tested {
    assert_eq!(left_behind_while_waiting(Holding::Nothing)?.ready, Ok(true));
    let said = "the store of a collection `notes` removed earlier is still held by the running engine: run `sift stop` \
                first, or pick another name";
    assert_eq!(left_behind_while_waiting(Holding::Home)?.ready, Err(Fault::Refused(said.to_owned())));
    Ok(())
}

use std::io::{self, Cursor, Read};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, from_str, json};
use sift_cli::named::Offering;
use sift_cli::settle::{Chosen, choose};
use sift_engine::config::{Config, WorkerAt};
use sift_engine::fault::Fault;
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Arrival, Download, Served, Transport, Unreached};
use sift_model::formula::Purpose;
use sift_testkit::depot::Depot;
use sift_testkit::tiny::TinyModel;

use crate::named::{Counter, OFFERED_NAME};
use crate::rig::{Tested, at};

const WORKER: &str = "tok@models.example.org:7000";

type Serving = fn(&Depot, &Download<'_>) -> Result<Arrival, Unreached>;

struct Counterfeit {
    depot: Arc<Depot>,
    serving: Serving,
}

impl Transport for Counterfeit {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        (self.serving)(&self.depot, asked)
    }
}

fn chosen(counter: &Counter, choice: Chosen, serving: Serving) -> Result<String, Fault> {
    let dial = || {
        let lent: Box<dyn Transport> = Box::new(Counterfeit { depot: Arc::clone(&counter.depot), serving });
        Ok(lent)
    };
    let entries = std::slice::from_ref(counter.depot.entry());
    choose(&counter.home, choice, &mut Offering { entries, dial: &dial, onlooker: &mut Silent })
}

fn named(kind: Purpose, worker: Option<&str>) -> Chosen {
    Chosen { kind, package: Some(PathBuf::from(OFFERED_NAME)), worker: worker.map(str::to_owned) }
}

#[test]
fn a_model_chosen_by_its_name_is_fetched_and_kept_with_its_worker_until_it_is_cleared() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    let told: Value = from_str(&chosen(&counter, named(Purpose::Embedding, Some(WORKER)), Depot::ask)?)?;
    let place = counter.resting_place();
    assert_eq!(at(&told, "/model"), json!(place.to_string_lossy()));
    assert_eq!(at(&told, "/worker"), json!("models.example.org:7000"));
    let worker = Some(WorkerAt::parse(WORKER)?);
    assert_eq!(counter.home.read()?, Config { model: Some(place), worker, ..Config::default() });
    let cleared = Chosen { kind: Purpose::Embedding, package: None, worker: None };
    let emptied: Value = from_str(&chosen(&counter, cleared, Depot::ask)?)?;
    assert_eq!((emptied, counter.home.read()?), (json!({"model": null}), Config::default()));
    Ok(())
}

#[test]
fn a_ranker_chosen_by_its_name_is_fetched_and_kept_beside_the_model() -> Tested {
    let counter = Counter::holding(TinyModel::Ranker, Purpose::Ranking)?;
    let told: Value = from_str(&chosen(&counter, named(Purpose::Ranking, None), Depot::ask)?)?;
    let place = counter.resting_place();
    assert_eq!(told, json!({"ranker": place.to_string_lossy(), "worker": null}));
    assert_eq!(counter.home.read()?, Config { ranker: Some(place), ..Config::default() });
    Ok(())
}

#[test]
fn a_worker_that_is_written_wrong_is_refused_before_anything_is_fetched() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    for kind in [Purpose::Embedding, Purpose::Ranking] {
        let refused = chosen(&counter, named(kind, Some("models.example.org:7000")), Depot::ask);
        let said = "`models.example.org:7000` names no worker: write it as token@host:port".to_owned();
        assert_eq!(refused, Err(Fault::Refused(said)));
    }
    assert_eq!(counter.depot.asked(), Vec::<String>::new());
    assert_eq!(counter.home.read()?, Config::default());
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_refused_before_anything_is_fetched() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    std::fs::create_dir_all(&counter.home.folder)?;
    std::fs::write(counter.home.folder.join("letter.txt"), "a letter")?;
    let refused = chosen(&counter, named(Purpose::Embedding, None), Depot::ask);
    let folder = counter.home.folder.display();
    let said =
        format!("{folder} holds `letter.txt` but no sift.toml, so it is no sift 4 home: give an empty or new folder");
    assert_eq!(refused, Err(Fault::Refused(said)));
    assert_eq!(counter.depot.asked(), Vec::<String>::new());
    Ok(())
}

struct Silence;

impl Read for Silence {
    fn read(&mut self, _into: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::TimedOut.into())
    }
}

fn served(body: impl Read + Send + 'static) -> Arrival {
    Arrival { answered: Served::Whole, body: Box::new(body) }
}

fn turned(answered: Served) -> Arrival {
    Arrival { answered, body: Box::new(io::empty()) }
}

#[test]
fn a_fetch_that_fails_is_told_with_its_reason_and_leaves_the_configuration_as_it_was() -> Tested {
    let counter = Counter::holding(TinyModel::Qwen3, Purpose::Embedding)?;
    chosen(&counter, named(Purpose::Embedding, Some(WORKER)), Depot::ask)?;
    let before = counter.home.read()?;
    std::fs::remove_dir_all(counter.resting_place())?;
    let failing: [(Serving, &str); 5] = [
        (|_, _| Ok(served(io::empty())), "the connection ended after 0 of "),
        (|_, _| Ok(served(Silence)), "the server sent nothing of `"),
        (
            |_, asked| {
                let length = usize::try_from(asked.length).unwrap_or_default();
                Ok(served(Cursor::new(vec![0; length.saturating_add(1)])))
            },
            "the server sent more than the ",
        ),
        (|_, _| Ok(turned(Served::Moved("http://mirror.example.org/a".to_owned()))), "was sent on to `http://mirror"),
        (|_, _| Ok(turned(Served::Refused(404))), "the server answered 404 for `"),
    ];
    for (serving, reason) in failing {
        let failed = chosen(&counter, named(Purpose::Embedding, None), serving);
        assert!(matches!(&failed, Err(Fault::Failed(said)) if said.contains(reason)), "{reason}: {failed:?}");
        assert_eq!(counter.home.read()?, before, "{reason}");
        assert!(!counter.resting_place().try_exists()?, "{reason}");
    }
    Ok(())
}

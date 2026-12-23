use std::cell::Cell;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf, absolute};
use std::sync::Arc;

use serde_json::{Value, json as expected};
use sift_cli::named::{Offering, package};
use sift_core::time::Clock;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_fetch::progress::Silent;
use sift_fetch::transport::{Arrival, Download, Transport, Unreached};
use sift_fetch::unfetched::Unfetched;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_store::disk::Disk;
use sift_testkit::clock::Still;
use sift_testkit::depot::Depot;
use sift_testkit::tiny::{Pooled, TinyModel, packaged};
use tempfile::TempDir;

use crate::rig::{Tested, at, json, refused, sandbox, sift};

pub(crate) const OFFERED_NAME: &str = "tiny-offered";

struct LentDepot(Arc<Depot>);

impl Transport for LentDepot {
    fn ask(&self, asked: &Download<'_>) -> Result<Arrival, Unreached> {
        self.0.ask(asked)
    }
}

pub(crate) struct Counter {
    folder: TempDir,
    pub(crate) home: Home,
    built: PathBuf,
    pub(crate) depot: Arc<Depot>,
    dials: Cell<u32>,
}

impl Counter {
    fn stocked() -> Result<Self, Box<dyn Error>> {
        Self::holding(TinyModel::Qwen3, Purpose::Embedding)
    }

    pub(crate) fn holding(model: TinyModel, kind: Purpose) -> Result<Self, Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let built = packaged(&folder.path().join("built"), model, Pooled::Last)?;
        let depot = Arc::new(Depot::stocked(&built, OFFERED_NAME, kind)?);
        let clock: Arc<dyn Clock> = Arc::new(Still::default());
        let files = Arc::new(Disk::from(Arc::clone(&clock)));
        let home = Home::new(&folder.path().join("home"), files, clock);
        Ok(Self { folder, home, built, depot, dials: Cell::new(0) })
    }

    fn asked_for(&self, entries: &[Provided], written: PathBuf, kind: Purpose) -> Result<PathBuf, Fault> {
        let dial = || {
            self.dials.set(self.dials.get().saturating_add(1));
            let lent: Box<dyn Transport> = Box::new(LentDepot(Arc::clone(&self.depot)));
            Ok(lent)
        };
        package(&self.home, written, kind, &mut Offering { entries, dial: &dial, onlooker: &mut Silent })
    }

    fn offered(&self, written: &str, kind: Purpose) -> Result<PathBuf, Fault> {
        self.asked_for(std::slice::from_ref(self.depot.entry()), PathBuf::from(written), kind)
    }

    pub(crate) fn resting_place(&self) -> PathBuf {
        self.home.folder.join("packages").join(self.depot.entry().hash)
    }
}

fn absolutely(written: &str) -> Result<PathBuf, std::io::Error> {
    absolute(Path::new(written))
}

#[test]
fn a_name_that_is_offered_is_fetched_under_its_hash_and_not_asked_for_again() -> Tested {
    let counter = Counter::stocked()?;
    let placed = counter.offered(OFFERED_NAME, Purpose::Embedding)?;
    let asked = counter.depot.asked();
    assert_eq!(placed, counter.resting_place());
    assert_eq!(asked.len(), counter.depot.entry().files.len());
    for pin in counter.depot.entry().files {
        assert_eq!(fs::read(placed.join(pin.name))?, fs::read(counter.built.join(pin.name))?);
    }
    assert_eq!(counter.offered(OFFERED_NAME, Purpose::Embedding)?, placed);
    assert_eq!(counter.depot.asked(), asked);
    Ok(())
}

#[test]
fn an_existing_folder_is_returned_as_its_absolute_path_and_no_host_is_dialled() -> Tested {
    let counter = Counter::stocked()?;
    let whole = counter.folder.path().to_owned();
    let entries = std::slice::from_ref(counter.depot.entry());
    assert_eq!(counter.asked_for(entries, whole.clone(), Purpose::Embedding)?, whole);
    assert_eq!(counter.offered("tests", Purpose::Embedding)?, absolutely("tests")?);
    assert_eq!(counter.dials.get(), 0);
    Ok(())
}

#[test]
fn an_argument_that_is_no_plain_name_is_taken_as_a_folder() -> Tested {
    let counter = Counter::stocked()?;
    let long = "a".repeat(129);
    for written in ["no-such/package", "..", "-_-", "two words", "päckchen", long.as_str()] {
        assert_eq!(counter.offered(written, Purpose::Embedding)?, absolutely(written)?, "{written}");
    }
    assert_eq!(counter.dials.get(), 0);
    Ok(())
}

#[test]
fn an_empty_argument_is_refused_with_the_reason_of_the_path() -> Tested {
    let counter = Counter::stocked()?;
    let reason = absolutely("").err().map_or_default(|error| error.to_string());
    assert_eq!(counter.offered("", Purpose::Embedding), Err(Fault::Refused(reason)));
    assert_eq!(counter.dials.get(), 0);
    Ok(())
}

#[test]
fn a_plain_name_that_is_not_offered_is_refused_as_neither_package_nor_folder() -> Tested {
    let counter = Counter::stocked()?;
    for name in ["no-such-package".to_owned(), "a".repeat(128)] {
        let refusal = counter.asked_for(&[], PathBuf::from(&name), Purpose::Embedding);
        let said = format!(
            "sift provides no embedding package named `{name}`: no embedding package is provided yet, and no folder \
             of that name is here"
        );
        assert_eq!(refusal, Err(Fault::Refused(said)));
    }
    assert_eq!(counter.dials.get(), 0);
    Ok(())
}

#[test]
fn a_name_offered_for_the_other_kind_fails_with_the_wrong_kind_sentence() -> Tested {
    let counter = Counter::stocked()?;
    let said = "the package `tiny-offered` is an embedding package, not a ranking package: ask for the embedding \
                package";
    assert_eq!(counter.offered(OFFERED_NAME, Purpose::Ranking), Err(Fault::Failed(said.to_owned())));
    assert_eq!(counter.dials.get(), 0);
    Ok(())
}

#[test]
fn a_host_that_cannot_be_dialled_fails_with_the_reason_it_gave() -> Tested {
    let counter = Counter::stocked()?;
    let dial = || Err(Unfetched::Rootless("no trusted root is known here".to_owned()));
    let entries = std::slice::from_ref(counter.depot.entry());
    let mut offering = Offering { entries, dial: &dial, onlooker: &mut Silent };
    let said = "no trusted root is known here: give this machine trusted certificates, or copy the package folder \
                from another machine and give that folder instead of the name";
    let fault = package(&counter.home, PathBuf::from(OFFERED_NAME), Purpose::Embedding, &mut offering);
    assert_eq!(fault, Err(Fault::Failed(said.to_owned())));
    Ok(())
}

#[test]
fn a_host_that_serves_a_changed_byte_is_refused_and_nothing_is_put_in_place() -> Tested {
    let counter = Counter::stocked()?;
    let name = counter.depot.entry().files.first().ok_or("a pinned file")?.name;
    let mut bytes = fs::read(counter.built.join(name))?;
    if let Some(first) = bytes.first_mut() {
        *first ^= 1;
    }
    fs::write(counter.built.join(name), bytes)?;
    let said = format!(
        "`{name}` arrived with other bytes than the package names, and nothing was put in place: try again, or copy \
         the package folder from another machine and give that folder instead of the name"
    );
    assert_eq!(counter.offered(OFFERED_NAME, Purpose::Embedding), Err(Fault::Failed(said)));
    assert!(!counter.resting_place().try_exists()?);
    Ok(())
}

#[test]
fn the_command_refuses_a_name_that_sift_does_not_provide_and_keeps_no_model() -> Tested {
    let kit = sandbox()?;
    for (command, kind, provided) in
        [("model", "embedding", "voyage-4-nano"), ("ranker", "ranking", "multilingual-reranker-base")]
    {
        let said = format!(
            "sift: sift provides no {kind} package named `no-such-package`: the {kind} package is `{provided}`, and no \
             folder of that name is here"
        );
        assert_eq!(refused(&sift(&kit.home, &[command, "no-such-package"])?), (Some(1), said));
    }
    assert_eq!(at(&json(&sift(&kit.home, &["status"])?)?, "/model"), expected!("none"));
    Ok(())
}

#[test]
fn the_command_that_clears_the_model_does_not_look_up_the_name_beside_it() -> Tested {
    let kit = sandbox()?;
    let cleared = json(&sift(&kit.home, &["model", "no-such-package", "--none"])?)?;
    assert_eq!(at(&cleared, "/model"), Value::Null);
    Ok(())
}

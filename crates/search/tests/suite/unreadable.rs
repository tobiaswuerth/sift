use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::time::Deadline;
use sift_encode::Ranker;
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{LATE, Learned, Offer, Refusal, Request, Scope};
use sift_search::read::{Excerpt, View, read};
use sift_search::search;
use sift_store::failure::Failure;
use sift_store::files::{Draft, Files, Space};
use sift_testkit::clock::{Occurrence, Ticking};
use sift_testkit::kit::Kit;
use sift_testkit::memory::Memory;
use sift_testkit::ranker::FakeRanker;

use crate::buried::{buried, fielded};

type Tested = Result<(), Box<dyn std::error::Error>>;

pub(crate) const IN_PART: &str =
    "shut was searched in part, as some of its store could not be read: search again, and sync it if this stays";

pub(crate) enum Fate {
    Shut,
    ShutOnce,
    LateOnce,
    Changed(Occurrence),
}

struct Armed {
    ending: &'static str,
    fate: Fate,
}

struct Refusing {
    inner: Arc<Memory>,
    armed: Mutex<Option<Armed>>,
}

impl Refusing {
    fn refused(&self, path: &Path) -> Option<Failure> {
        let met = locked(&self.armed).take_if(|armed| path.to_string_lossy().ends_with(armed.ending));
        let Armed { ending, fate } = met?;
        let shut = || Failure::Refused { path: path.to_owned(), reason: "another program holds it".to_owned() };
        match fate {
            Fate::ShutOnce => Some(shut()),
            Fate::LateOnce => Some(Failure::Late(path.to_owned())),
            Fate::Shut => {
                *locked(&self.armed) = Some(Armed { ending, fate: Fate::Shut });
                Some(shut())
            }
            Fate::Changed(change) => {
                change();
                None
            }
        }
    }
}

impl Space for Refusing {}

impl Files for Refusing {
    fn length(&self, path: &Path) -> Result<u64, Failure> {
        self.inner.length(path)
    }

    fn create(&self, path: &Path) -> Result<Box<dyn Draft>, Failure> {
        self.inner.create(path)
    }

    fn read(&self, path: &Path, from: u64, length: u64, deadline: Deadline) -> Result<Vec<u8>, Failure> {
        if let Some(failure) = self.refused(path) {
            return Err(failure);
        }
        self.inner.read(path, from, length, deadline)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.rename(from, to)
    }

    fn link(&self, from: &Path, to: &Path) -> Result<(), Failure> {
        self.inner.link(from, to)
    }

    fn remove(&self, path: &Path) -> Result<(), Failure> {
        self.inner.remove(path)
    }

    fn list(&self, folder: &Path) -> Result<Vec<String>, Failure> {
        self.inner.list(folder)
    }

    fn settle(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.settle(folder)
    }

    fn erase(&self, folder: &Path) -> Result<(), Failure> {
        self.inner.erase(folder)
    }
}

struct Pair {
    open: Kit,
    shut: Arc<Collection>,
}

fn pair(ending: &'static str) -> Result<Pair, Box<dyn std::error::Error>> {
    let (open, other) = (Kit::new()?, Kit::new()?);
    open.tree.put("a.md", "zebra stripes");
    open.sync()?;
    other.tree.put("b.md", "zebra herds");
    other.sync()?;
    let shut = refusing(&other, ending, Fate::Shut)?;
    Ok(Pair { open, shut })
}

struct Watched {
    files: Arc<Refusing>,
    collection: Arc<Collection>,
}

fn watched(kit: &Kit) -> Result<Watched, Box<dyn std::error::Error>> {
    let files = Arc::new(Refusing { inner: Arc::clone(&kit.files), armed: Mutex::default() });
    let storage: Arc<dyn Files> = Arc::<Refusing>::clone(&files);
    let collection = Collection::open(storage, Arc::clone(&kit.clock), &PathBuf::from("store"), Arc::new(Alone))?;
    Ok(Watched { files, collection: Arc::new(collection) })
}

pub(crate) fn refusing(
    kit: &Kit,
    ending: &'static str,
    fate: Fate,
) -> Result<Arc<Collection>, Box<dyn std::error::Error>> {
    let Watched { files, collection } = watched(kit)?;
    *locked(&files.armed) = Some(Armed { ending, fate });
    Ok(collection)
}

#[test]
fn a_collection_whose_files_cannot_be_read_costs_the_others_nothing_and_names_no_file() -> Tested {
    for ending in [".text", ".lex"] {
        let Pair { open, shut } = pair(ending)?;
        let mut scopes = open.scopes();
        scopes.push(Scope { name: "shut".to_owned(), collection: shut });
        let deadline = Deadline::within(open.clock.as_ref(), Duration::from_secs(30));
        for query in ["zebra", "\"zebra\"", "zeb*"] {
            let answer = search(&open.pool, &scopes, &Request::one(query, 4_000), deadline, &Learned::default())?;
            let texts: Vec<(&str, &str)> = answer
                .hits
                .iter()
                .filter(|hit| !hit.text.is_empty())
                .map(|hit| (hit.at.as_str(), hit.text.as_str()))
                .collect();
            assert_eq!(texts, [("kit/a.md:1-1", "zebra stripes")], "{ending} {query}");
            assert_eq!(answer.partial.as_deref(), Some(IN_PART), "{ending} {query}");
        }
    }
    Ok(())
}

#[test]
fn a_passage_that_cannot_be_read_for_ranking_leaves_the_order_and_names_no_file() -> Tested {
    let Pair { open, shut } = pair(".text")?;
    let mut scopes = open.scopes();
    scopes.push(Scope { name: "shut".to_owned(), collection: shut });
    let deadline = Deadline::within(open.clock.as_ref(), Duration::from_secs(30));
    let ranker: Arc<dyn Ranker> = Arc::new(FakeRanker::new("rank"));
    let learned = Learned { meaning: Offer::Off, ranking: Offer::Ready(ranker) };
    let answer = search(&open.pool, &scopes, &Request::one("zebra", 4_000), deadline, &learned)?;
    assert!(answer.hits.iter().any(|hit| hit.at == "kit/a.md:1-1"));
    let told = format!("ranking was left out: a passage could not be read; {IN_PART}");
    assert_eq!(answer.partial.as_deref(), Some(told.as_str()));
    Ok(())
}

fn shut(kit: &Kit, fate: Fate) -> Result<Vec<Scope>, Box<dyn std::error::Error>> {
    Ok(vec![Scope { name: "shut".to_owned(), collection: refusing(kit, ".lex", fate)? }])
}

#[test]
fn a_field_that_cannot_be_looked_up_is_told_as_a_store_read_in_part_and_no_file_is_named() -> Tested {
    let kit = fielded()?;
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let request = Request { fields: vec!["colour".to_owned()], ..Request::one("common", 100_000) };
    let once = search(&kit.pool, &shut(&kit, Fate::ShutOnce)?, &request, deadline, &Learned::default())?;
    assert_eq!((once.hits.len(), once.partial.as_deref()), (21, Some(IN_PART)));
    let unknown = Request { fields: vec!["size".to_owned()], ..request };
    let listed = search(&kit.pool, &shut(&kit, Fate::ShutOnce)?, &unknown, deadline, &Learned::default())?;
    let told = listed.partial.unwrap_or_default();
    assert!(told.contains("the field `size`") && told.ends_with(IN_PART), "{told}");
    let wanted = Excerpt { shape: &View::Lines, size: 100, fields: &["colour".to_owned()] };
    let refused = read(&shut(&kit, Fate::Shut)?, "shut/held.md", wanted, deadline).err();
    assert!(matches!(refused, Some(Refusal::Store(Failure::Refused { .. }))), "{refused:?}");
    Ok(())
}

fn shaded() -> Result<Kit, Box<dyn std::error::Error>> {
    let kit = Kit::new()?;
    kit.tree.put("gone.md", "---\nauthor: Ann\n---\ncommon gull");
    kit.tree.put("held.md", "---\nshade: blue\n---\nthe old tern");
    buried(&kit, &["gone.md"])?;
    Ok(kit)
}

#[test]
fn a_filter_on_a_field_that_is_held_is_never_refused_however_soon_the_clock_runs_out() -> Tested {
    let kit = shaded()?;
    let ticking = Arc::new(Ticking::default());
    ticking.tick(Duration::from_micros(1));
    let request = Request { filter: Some("shade = blue".to_owned()), ..Request::one("tern", 4_000) };
    let mut found = Vec::new();
    for budget in (0..200).chain([1_000_000]) {
        let cold = Collection::open(
            Arc::<Memory>::clone(&kit.files),
            Arc::<Ticking>::clone(&ticking),
            &PathBuf::from("store"),
            Arc::new(Alone),
        )?;
        let scopes = vec![Scope { name: "cold".to_owned(), collection: Arc::new(cold) }];
        let idle = Pool::start(0, Arc::<Ticking>::clone(&ticking))?;
        let deadline = Deadline::within(ticking.as_ref(), Duration::from_micros(budget));
        let answer = search(&idle, &scopes, &request, deadline, &Learned::default())?;
        idle.close()?;
        assert_eq!(answer.partial.as_deref().filter(|told| *told != LATE), None, "budget {budget}");
        found.push(answer.partial.is_none());
    }
    assert_eq!((found.first(), found.last()), (Some(&false), Some(&true)));
    Ok(())
}

#[test]
fn a_document_that_changes_while_its_fields_are_looked_up_is_read_as_it_was() -> Tested {
    let kit = shaded()?;
    let Watched { files, collection } = watched(&kit)?;
    let changed = Kit {
        files: Arc::clone(&kit.files),
        tree: Arc::clone(&kit.tree),
        clock: Arc::clone(&kit.clock),
        pool: Pool::start(2, Arc::clone(&kit.clock))?,
        collection: Arc::clone(&collection),
        converter: None,
    };
    let (sender, told) = channel();
    let change = move || {
        changed.tree.put("held.md", "the new tern");
        let synced = changed.sync().map(|report| report.changed);
        sender.send(synced).unwrap_or_default();
    };
    *locked(&files.armed) = Some(Armed { ending: ".lex", fate: Fate::Changed(Box::new(change)) });
    let scopes = vec![Scope { name: "kit".to_owned(), collection }];
    let deadline = Deadline::within(kit.clock.as_ref(), Duration::from_secs(30));
    let shown = ["shade".to_owned()];
    let before = read(&scopes, "kit/held.md", Excerpt { shape: &View::Lines, size: 100, fields: &shown }, deadline)?;
    assert_eq!(told.try_recv()?, Ok(1));
    assert!(before.text.ends_with("the old tern"), "{before:?}");
    assert_eq!(before.fields.iter().map(|field| field.value.as_str()).collect::<Vec<_>>(), ["blue"]);
    let after = read(&scopes, "kit/held.md", Excerpt { shape: &View::Lines, size: 100, fields: &[] }, deadline)?;
    assert_eq!(after.text, "the new tern");
    Ok(())
}

#[test]
fn a_field_that_cannot_be_looked_up_in_time_is_neither_refused_nor_called_unreadable() -> Tested {
    let kit = fielded()?;
    let cold = Collection::open(
        Arc::<Memory>::clone(&kit.files),
        Arc::clone(&kit.clock),
        &PathBuf::from("store"),
        Arc::new(Alone),
    )?;
    let scopes = vec![Scope { name: "cold".to_owned(), collection: Arc::new(cold) }];
    let passed = Deadline::within(kit.clock.as_ref(), Duration::ZERO);
    let request = Request { filter: Some("colour = red".to_owned()), ..Request::one("common", 4_000) };
    let answer = search(&kit.pool, &scopes, &request, passed, &Learned::default())?;
    assert_eq!((answer.hits.len(), answer.partial.as_deref()), (0, Some(LATE)));
    Ok(())
}

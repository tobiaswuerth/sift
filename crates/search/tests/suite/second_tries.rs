use std::collections::{BTreeSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::Duration;

use sift_core::held::locked;
use sift_core::help::Alone;
use sift_core::time::{Clock, Deadline, Moment};
use sift_index::collection::Collection;
use sift_sched::pool::Pool;
use sift_search::answer::{Answer, Learned, Refusal, Request, Scope};
use sift_search::search;
use sift_store::manifest::{Manifest, text_name};
use sift_testkit::clock::{Occurrence, Still, Ticking};
use sift_testkit::kit::{Kit, NAME};
use sift_testkit::memory::Memory;

type Tested = Result<(), Box<dyn std::error::Error>>;

const IN_PART: &str = "was searched in part, as";
const TOO_SMALL: usize = 60;
const WAITING_LOOKS: u64 = 8;
const BUDGETS: std::ops::Range<u64> = 1..90;

struct Between {
    searching: ThreadId,
    ticking: Ticking,
    watched: OnceLock<Arc<Collection>>,
    lost: AtomicUsize,
    before_each_try: Mutex<VecDeque<Occurrence>>,
}

impl Between {
    fn new() -> Arc<Self> {
        let searching = std::thread::current().id();
        let (watched, before_each_try) = (OnceLock::new(), Mutex::default());
        Arc::new(Self { searching, ticking: Ticking::default(), watched, lost: AtomicUsize::new(0), before_each_try })
    }

    fn meet(&self) {
        let lost = self.watched.get().map_or(0, |collection| collection.snapshot().damaged().len());
        if self.lost.swap(lost, Ordering::SeqCst) < lost {
            let event = locked(&self.before_each_try).pop_front();
            if let Some(event) = event {
                event();
            }
        }
    }
}

impl Clock for Between {
    fn now(&self) -> Moment {
        if std::thread::current().id() == self.searching {
            self.meet();
        }
        self.ticking.now()
    }

    fn rest(&self, span: Duration) {
        self.ticking.rest(span);
    }
}

struct Herd {
    kit: Kit,
    idle: Pool,
    segments: Vec<u64>,
}

struct Tried {
    files: Arc<Memory>,
    clock: Arc<Between>,
    scopes: Vec<Scope>,
}

fn herd(texts: &[(&str, &str)]) -> Result<Herd, Box<dyn std::error::Error>> {
    let kit = Kit::timed(Arc::new(Still::default()))?;
    for (path, text) in texts {
        kit.tree.put(path, text);
        kit.sync()?;
    }
    let segments: Vec<u64> = kit.collection.snapshot().manifest().segments.iter().map(|segment| segment.id).collect();
    assert_eq!(segments.len(), texts.len());
    Ok(Herd { kit, idle: Pool::start(0, Arc::new(Still::default()))?, segments })
}

impl Herd {
    fn struck(&self) -> Result<Tried, Box<dyn std::error::Error>> {
        let files = Arc::new(self.kit.files.faults.restarted());
        let clock = Between::new();
        let timing: Arc<dyn Clock> = Arc::<Between>::clone(&clock);
        let storage = Arc::<Memory>::clone(&files);
        let collection = Arc::new(Collection::open(storage, timing, Path::new("store"), Arc::new(Alone))?);
        let scopes = vec![Scope { name: NAME.to_owned(), collection: Arc::clone(&collection) }];
        assert!(clock.watched.set(collection).is_ok(), "one collection is watched");
        let tried = Tried { files, clock, scopes };
        tried.damage(self.segment(0)?);
        Ok(tried)
    }

    fn segment(&self, place: usize) -> Result<u64, Box<dyn std::error::Error>> {
        Ok(*self.segments.get(place).ok_or("a segment")?)
    }

    fn asked(&self, tried: &Tried, request: &Request, budget: u64) -> Result<Answer, Refusal> {
        let deadline = Deadline::within(tried.clock.as_ref(), Duration::from_micros(budget));
        search(&self.idle, &tried.scopes, request, deadline, &Learned::default())
    }
}

impl Tried {
    fn damage(&self, segment: u64) {
        self.files.faults.damage(&Path::new("store").join(text_name(segment)), 30);
    }

    fn before_the_next(&self, event: impl FnOnce() + Send + 'static) {
        locked(&self.clock.before_each_try).push_back(Box::new(event));
    }

    fn hurry_the_next(&self) {
        let clock = Arc::clone(&self.clock);
        self.before_the_next(move || clock.ticking.tick(Duration::from_micros(1)));
    }
}

fn texts(answer: &Answer) -> usize {
    answer.hits.iter().filter(|hit| !hit.text.is_empty()).count()
}

fn zebras() -> Result<Herd, Box<dyn std::error::Error>> {
    herd(&[
        ("hurt.md", "zebra plains hurt"),
        ("a.md", "zebra plains one"),
        ("b.md", "zebra plains two"),
        ("c.md", "zebra plains six"),
        ("best.md", "zebra zebra zebra zebra"),
    ])
}

#[test]
fn a_text_the_first_try_showed_is_not_lost_to_a_hurried_second_that_never_reached_it() -> Tested {
    let herd = zebras()?;
    for size in [150, 200, 240] {
        let mut lost = BTreeSet::new();
        for budget in BUDGETS {
            let tried = herd.struck()?;
            tried.hurry_the_next();
            let answer = herd.asked(&tried, &Request::one("zebra", size), budget)?;
            if !answer.hits.iter().any(|hit| hit.at.starts_with("kit/best.md") && !hit.text.is_empty()) {
                lost.insert(budget);
            }
        }
        assert_eq!(lost, BTreeSet::new(), "size {size}");
    }
    herd.idle.close()?;
    Ok(())
}

#[test]
fn that_more_was_found_than_fits_is_not_lost_to_a_hurried_second_try() -> Tested {
    let herd = zebras()?;
    let mut lost = BTreeSet::new();
    for budget in BUDGETS {
        let tried = herd.struck()?;
        tried.hurry_the_next();
        let answer = herd.asked(&tried, &Request::one("zebra", TOO_SMALL), budget)?;
        let damaged = tried.scopes.iter().any(|scope| !scope.collection.snapshot().damaged().is_empty());
        assert_eq!((texts(&answer), damaged), (0, true), "a second try was made");
        if answer.more == 0 {
            lost.insert(budget);
        }
    }
    assert_eq!(lost, BTreeSet::new());
    herd.idle.close()?;
    Ok(())
}

fn renewed_between(
    herd: &Herd,
    spoil: impl Fn(&Memory, &str) + Send + 'static,
) -> Result<Renewed, Box<dyn std::error::Error>> {
    let clock = Between::new();
    let files = Arc::new(herd.kit.files.faults.restarted());
    let kit = Arc::new(Kit::over(Arc::clone(&files), Arc::clone(&herd.kit.tree), Arc::<Between>::clone(&clock))?);
    assert!(clock.watched.set(Arc::clone(&kit.collection)).is_ok(), "one collection is watched");
    let tried = Tried { files, clock, scopes: kit.scopes() };
    tried.damage(herd.segment(0)?);
    let (syncing, older) = (Arc::clone(&kit), herd.segments.clone());
    tried.before_the_next(move || {
        syncing.tree.put("b.md", "zebra plains two again");
        syncing.tree.put("c.md", "zebra plains six again");
        assert!(syncing.sync().is_ok(), "a sync publishes between the tries");
        let snapshot = syncing.collection.snapshot();
        let written = snapshot.manifest().segments.iter().map(|segment| segment.id);
        let newer: Vec<u64> = written.filter(|id| !older.contains(id)).collect();
        assert_ne!(newer, Vec::<u64>::new(), "the sync wrote what changed");
        for id in newer {
            spoil(&syncing.files, &text_name(id));
        }
    });
    Ok(Renewed { tried, _kit: kit })
}

struct Renewed {
    tried: Tried,
    _kit: Arc<Kit>,
}

#[test]
fn a_second_try_that_met_new_damage_is_not_what_a_hurried_third_is_measured_by() -> Tested {
    let herd = zebras()?;
    let found = |answer: &Answer| (answer.partial.as_ref().is_some_and(|told| told.contains(IN_PART)), texts(answer));
    let mut seen = BTreeSet::new();
    for budget in BUDGETS.step_by(9) {
        let Renewed { tried, _kit } =
            renewed_between(&herd, |files, text| files.faults.damage(&Path::new("store").join(text), 30))?;
        tried.hurry_the_next();
        seen.insert(found(&herd.asked(&tried, &Request::one("zebra", 4_000), budget)?));
    }
    assert_eq!(seen, BTreeSet::from([(false, 2), (true, 4)]));
    herd.idle.close()?;
    Ok(())
}

#[test]
fn a_second_try_of_which_a_step_broke_off_does_not_replace_a_first_that_showed_more() -> Tested {
    let herd = zebras()?;
    let Renewed { tried, _kit } = renewed_between(&herd, |files, text| files.faults.unwind_on_read(text, 0))?;
    let answer = herd.asked(&tried, &Request::one("\"zebra plains\"", 4_000), 1)?;
    assert_eq!(texts(&answer), 3, "{:?}", answer.partial);
    herd.idle.close()?;
    Ok(())
}

#[test]
fn a_second_try_that_is_refused_since_a_sync_published_leaves_the_first_answer() -> Tested {
    let herd =
        herd(&[("hurt.md", "---\nyear: 2020\n---\nzebra hurt"), ("dated.md", "---\nyear: 2020\n---\nzebra plains")])?;
    let tried = herd.struck()?;
    let collection = Arc::clone(&tried.scopes.first().ok_or("a scope")?.collection);
    let request = Request { filter: Some("year = 2020".to_owned()), ..Request::one("zebra", 4_000) };
    let emptied = Arc::clone(&collection);
    tried.before_the_next(move || {
        let number = emptied.snapshot().manifest().number;
        let published = emptied.turn().publish(Manifest { number, ..Manifest::default() });
        assert_eq!(published.err(), None, "the sync publishes between the tries");
    });
    let answer = herd.asked(&tried, &request, 1)?;
    assert_eq!(answer.hits.iter().map(|hit| hit.at.as_str()).collect::<Vec<_>>(), ["kit/dated.md:1-4"]);
    assert_eq!(collection.snapshot().parts().len(), 0);
    let refused = herd.asked(&tried, &request, 1).err().map(|refusal| refusal.to_string());
    assert_eq!(
        refused.as_deref(),
        Some("no searched collection holds the field `year` the filter names; they hold: none")
    );
    herd.idle.close()?;
    Ok(())
}

#[test]
fn a_search_that_finds_damage_while_a_sync_holds_the_turn_answers_by_its_deadline() -> Tested {
    let herd = zebras()?;
    let request = Request::one("zebra", 4_000);
    let ticking = || -> Result<Tried, Box<dyn std::error::Error>> {
        let tried = herd.struck()?;
        tried.clock.ticking.tick(Duration::from_micros(1));
        Ok(tried)
    };
    let mut least = 1;
    while texts(&herd.asked(&ticking()?, &request, least)?) < 4 {
        least += 1;
    }
    let tried = ticking()?;
    let collection = Arc::clone(&tried.scopes.first().ok_or("a scope")?.collection);
    let publishing = collection.turn();
    let answer = herd.asked(&tried, &request, least + WAITING_LOOKS)?;
    assert_eq!((texts(&answer), publishing.losses()), (4, 0), "{:?}", answer.partial);
    drop(publishing);
    herd.idle.close()?;
    Ok(())
}

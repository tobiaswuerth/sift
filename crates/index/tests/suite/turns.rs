use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use sift_core::help::Alone;
use sift_core::time::{Clock, Deadline, Moment};
use sift_index::collection::{Collection, forsaken};
use sift_store::failure::Failure;
use sift_store::files::Files;
use sift_store::manifest::Manifest;
use sift_testkit::clock::until;

use crate::rig::{FOLDER, Rig, Tested, raw, segment, text_path};

const LOOKS: u64 = 5;
const PLACED: [&str; 3] = ["seg/7.text", "catalog/8", "pages/9"];
const DRAFT: &str = "seg/10.lex";

#[derive(Default)]
struct Watched {
    taken: AtomicBool,
    freed: AtomicBool,
    looks: AtomicU64,
}

impl Clock for Watched {
    fn now(&self) -> Moment {
        let step = u64::from(self.taken.load(Ordering::SeqCst));
        Moment::default().after(Duration::from_secs(self.looks.fetch_add(step, Ordering::SeqCst)))
    }

    fn rest(&self, _span: Duration) {}
}

struct Watching {
    clock: Arc<Watched>,
    collection: Collection,
    lost: Failure,
}

fn watching() -> Result<Watching, Box<dyn std::error::Error>> {
    let (rig, clock) = (Rig::new(), Arc::new(Watched::default()));
    let timing: Arc<dyn Clock> = Arc::<Watched>::clone(&clock);
    let storage = Arc::<sift_testkit::memory::Memory>::clone(&rig.files);
    let collection = Collection::open(storage, timing, Path::new(FOLDER), Arc::new(Alone))?;
    let made = segment(&collection, &["alpha"])?;
    let lost = text_path(made.id);
    collection.turn().publish(Manifest { segments: vec![made], ..Manifest::default() })?;
    rig.files.remove(&lost)?;
    Ok(Watching { clock, collection, lost: Failure::Missing(lost) })
}

impl Watching {
    fn handed_over<T: Send>(&self, waited: impl FnOnce() -> T) -> (T, bool) {
        let Self { clock, collection, .. } = self;
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let publishing = collection.turn();
                clock.taken.store(true, Ordering::SeqCst);
                until(|| clock.looks.load(Ordering::SeqCst) >= LOOKS);
                clock.freed.store(true, Ordering::SeqCst);
                drop(publishing);
            });
            until(|| clock.taken.load(Ordering::SeqCst));
            (waited(), clock.freed.load(Ordering::SeqCst))
        })
    }
}

#[test]
fn a_taken_turn_is_waited_for_look_after_look_until_its_holder_lets_it_go() -> Tested {
    let publishing = watching()?;
    assert_eq!(publishing.handed_over(|| publishing.collection.turn().losses()), (0, true));
    let losing = watching()?;
    let given_up = || forsaken(&losing.collection, &losing.lost, Deadline::never());
    assert_eq!(losing.handed_over(given_up), (true, true));
    assert_eq!(losing.collection.turn().losses(), 1);
    Ok(())
}

#[test]
fn a_wait_for_a_turn_ends_when_its_deadline_passes_while_it_waits() -> Tested {
    let Watching { clock, collection, lost } = watching()?;
    let held = collection.turn();
    clock.taken.store(true, Ordering::SeqCst);
    let deadline = Deadline::within(clock.as_ref(), Duration::from_secs(LOOKS));
    assert!(!forsaken(&collection, &lost, deadline));
    assert!(clock.looks.load(Ordering::SeqCst) > LOOKS, "it looked until the time was up");
    drop(held);
    clock.taken.store(false, Ordering::SeqCst);
    assert!(forsaken(&collection, &lost, Deadline::never()));
    Ok(())
}

fn placed(collection: &Collection) -> Result<(), Failure> {
    collection.files().draft(DRAFT)?.seal()?;
    PLACED.iter().try_for_each(|name| collection.files().place(name, &raw(b"placed")).map(|_imprint| ()))
}

fn left(rig: &Rig) -> Result<Vec<String>, Failure> {
    let mut left = Vec::new();
    for folder in ["seg", "catalog", "pages", "tmp"] {
        left.extend(rig.files.list(&Path::new(FOLDER).join(folder))?);
    }
    Ok(left)
}

#[test]
fn what_is_written_under_a_turn_stays_though_the_store_is_cleared_beside_it() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let turn = collection.turn();
    placed(&collection)?;
    let written = left(&rig)?;
    collection.files().clear()?;
    assert_eq!((written.len(), left(&rig)?), (4, written));
    drop(turn);
    collection.files().clear()?;
    assert_eq!(left(&rig)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn what_a_writer_wrote_stays_until_the_last_writer_is_gone() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    let (one, other) = (collection.files().writing(), collection.files().writing());
    placed(&collection)?;
    let written = left(&rig)?;
    drop(one);
    collection.files().clear()?;
    assert_eq!((written.len(), left(&rig)?), (4, written));
    drop(other);
    collection.files().clear()?;
    assert_eq!(left(&rig)?, Vec::<String>::new());
    Ok(())
}

#[test]
fn a_draft_that_is_gone_already_is_scrapped_without_a_fault() -> Tested {
    let rig = Rig::new();
    let collection = rig.collection()?;
    collection.files().draft(DRAFT)?.seal()?;
    collection.files().scrap(DRAFT)?;
    assert_eq!(left(&rig)?, Vec::<String>::new());
    assert_eq!(collection.files().scrap(DRAFT), Ok(()));
    Ok(())
}

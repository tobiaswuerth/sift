use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_engine::call::{Call, Wait};
use sift_engine::changes;
use sift_engine::config::Origin;
use sift_engine::engine::Engine;
use sift_engine::home::Home;
use sift_engine::reply::PagesReading;
use sift_store::disk::Disk;
use sift_testkit::clock::{Occurrence, Still};

use crate::remote::remote;
use crate::rig::{Tested, status, sync};
use crate::scans::{Scans, detail, only, read_out};

const GONE: &str = "the collection was removed: its pages are read no further";
const READING_THREAD: &str = "sift-reading";

struct Watching {
    still: Arc<Still>,
    event: Mutex<Option<Occurrence>>,
}

impl Clock for Watching {
    fn now(&self) -> Moment {
        if std::thread::current().name() == Some(READING_THREAD) {
            let event = locked(&self.event).take();
            if let Some(event) = event {
                event();
            }
        }
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
    }
}

fn watched(scans: &mut Scans) -> Arc<Watching> {
    let still = Arc::clone(&scans.rig.clock);
    let watching = Arc::new(Watching { still: Arc::clone(&still), event: Mutex::default() });
    let shared: Arc<dyn Clock> = still;
    let timing: Arc<dyn Clock> = Arc::<Watching>::clone(&watching);
    scans.rig.home = Home::new(&scans.rig.home.folder, Arc::new(Disk::from(shared)), timing);
    watching
}

#[test]
fn a_collection_removed_between_the_turn_and_the_loan_of_the_reader_ends_its_pages_with_that() -> Tested {
    let mut scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let watching = watched(&mut scans);
    let engine = Arc::new(scans.engine()?);
    let (reached, home) = (Arc::new(OnceLock::<Weak<Engine>>::new()), scans.rig.home.clone());
    assert_eq!(reached.set(Arc::downgrade(&engine)).ok(), Some(()), "one engine is reached");
    let held = Arc::clone(&reached);
    *locked(&watching.event) = Some(Box::new(move || {
        let removed = changes::change(&home, |config| {
            config.collections.clear();
            Ok(())
        });
        assert_eq!(removed.err(), None);
        let listed = held.get().and_then(Weak::upgrade).map(|up| up.call(&Call::Collections).err());
        assert_eq!(listed, Some(None));
    }));
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!(synced.pages.reading, PagesReading::Ended(GONE.to_owned()));
    assert_eq!(synced.fault, Some(format!("pages: {GONE}")));
    assert_eq!(scans.fake.asked(0), Vec::<String>::new());
    Ok(())
}

fn assert_second_ends_while_first_is_read(changed: fn(&Scans) -> Origin, why: fn(&Path) -> String) -> Tested {
    let scans = Scans::new()?;
    scans.collection("first", &["a.bmp"])?;
    let folder = scans.collection("second", &["b.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = scans.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    let elsewhere = changed(&scans);
    scans.rig.configure(|config| drop(config.collections.insert("second".to_owned(), elsewhere)))?;
    status(&engine)?;
    scans.fake.let_go("a.bmp", 1);
    read_out(&scans);
    scans.rig.configure(|config| drop(config.collections.insert("second".to_owned(), Origin::Folder(folder))))?;
    let pages = detail(&engine, "second")?.pages.waiting;
    assert_eq!((pages.pages, pages.reading), (1, PagesReading::Ended(why(&scans.rig.home.folder))));
    assert_eq!(scans.running.load(Ordering::SeqCst), 0);
    Ok(())
}

#[test]
fn a_collection_that_moves_to_another_engine_before_its_turn_ends_its_pages_as_removed() -> Tested {
    assert_second_ends_while_first_is_read(|_| Origin::Remote(remote()), |_| GONE.to_owned())
}

#[test]
fn a_collection_that_cannot_be_opened_when_its_turn_comes_ends_its_pages_with_the_fault() -> Tested {
    assert_second_ends_while_first_is_read(
        |scans| Origin::Folder(scans.rig.home.folder.clone()),
        |home| {
            let shown = home.display();
            format!("{shown}: overlaps sift's own folder {shown}, whose files a collection cannot index")
        },
    )
}

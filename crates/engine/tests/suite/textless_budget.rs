use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::Wait;
use sift_engine::engine::{Engine, Options};
use sift_engine::home::Home;
use sift_engine::reply::Textless;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, Ticking};

use crate::rig::{Rig, Tested, Unplugged, options, settled, status, sync};

const NOTES: u64 = 600;
const BEFORE_A_READ: Duration = Duration::from_millis(100);
const TOO_LATE: Duration = Duration::from_secs(1);

#[derive(Clone, Copy)]
enum Ticks {
    Engine,
    EngineAndDisk,
}

struct Ticked {
    rig: Rig,
    clock: Arc<Ticking>,
    engine: Engine,
    folder: PathBuf,
}

fn note(number: u64) -> String {
    format!("---\npages: 2\npages_without_text: 1\n---\n\nNote {number}.\n")
}

fn ticked(ticks: Ticks, chosen: Options) -> Result<Ticked, Box<dyn Error>> {
    let rig = Rig::new()?;
    let names: Vec<String> = (0..NOTES).map(|number| format!("note{number:03}.md")).collect();
    let texts: Vec<String> = (0..NOTES).map(note).collect();
    let files: Vec<(&str, &str)> = names.iter().map(String::as_str).zip(texts.iter().map(String::as_str)).collect();
    let folder = rig.folder("notes", &files)?;
    rig.add("notes", &folder)?;
    let clock = Arc::new(Ticking::default());
    let shared: Arc<dyn Clock> = Arc::<Ticking>::clone(&clock);
    let stored: Arc<dyn Clock> = match ticks {
        Ticks::Engine => Arc::new(Still::default()),
        Ticks::EngineAndDisk => Arc::clone(&shared),
    };
    let home = Home::new(&rig.dir.path().join("home"), Arc::new(Disk::from(stored)), shared);
    let engine = Engine::open(home, chosen, Arc::new(Unplugged))?;
    sync(&engine, &[], Wait::Words)?;
    settled(&engine);
    Ok(Ticked { rig, clock, engine, folder })
}

const fn part(documents: u64) -> Textless {
    Textless { documents, pages: documents, named: Vec::new(), whole: false, fault: None }
}

const fn all(documents: u64) -> Textless {
    Textless { documents, pages: documents, named: Vec::new(), whole: true, fault: None }
}

impl Ticked {
    fn look(&self, step: Duration) -> Result<Textless, Box<dyn Error>> {
        self.clock.tick(step);
        let answered = status(&self.engine);
        self.clock.tick(Duration::ZERO);
        let detail = answered?.collections.into_iter().next().ok_or("a collection")?;
        assert_eq!(detail.segments, 1);
        Ok(detail.textless)
    }

    fn counted(&self, step: Duration) -> Result<Textless, Box<dyn Error>> {
        Ok(Textless { named: Vec::new(), ..self.look(step)? })
    }

    fn resync(&self) -> Tested {
        sync(&self.engine, &[], Wait::Words)?;
        settled(&self.engine);
        Ok(())
    }
}

#[test]
fn a_look_with_no_time_left_goes_one_stride_at_every_status_until_the_whole_is_seen() -> Tested {
    let kit = ticked(Ticks::Engine, options())?;
    assert_eq!(kit.counted(TOO_LATE)?, part(256));
    assert_eq!(kit.counted(TOO_LATE)?, part(512));
    assert_eq!(kit.counted(TOO_LATE)?, all(NOTES));
    Ok(())
}

#[test]
fn a_whole_look_costs_nothing_until_a_sync_changes_the_collection() -> Tested {
    let kit = ticked(Ticks::Engine, options())?;
    let whole = kit.look(Duration::ZERO)?;
    let first = whole.named.first().ok_or("a note")?.path.clone();
    assert_eq!(Textless { named: Vec::new(), ..whole }, all(NOTES));
    assert_eq!(kit.counted(TOO_LATE)?, all(NOTES));
    kit.resync()?;
    assert_eq!(kit.counted(TOO_LATE)?, all(NOTES));
    fs::remove_file(kit.folder.join(first))?;
    kit.resync()?;
    assert_eq!(kit.counted(TOO_LATE)?, part(255));
    assert_eq!(kit.counted(Duration::ZERO)?, all(NOTES.saturating_sub(1)));
    Ok(())
}

#[test]
fn a_look_that_breaks_off_says_why_and_the_next_status_goes_on() -> Tested {
    let mut chosen = options();
    chosen.deadline = Duration::from_millis(150);
    let kit = ticked(Ticks::EngineAndDisk, chosen)?;
    let read = kit.rig.dir.path().join("home").join("stores").join("notes").join("seg/0.text");
    let fault = Some(format!("reading {} passed its deadline", read.display()));
    assert_eq!(kit.counted(BEFORE_A_READ)?, Textless { fault, ..part(0) });
    assert_eq!(kit.counted(Duration::ZERO)?, all(NOTES));
    Ok(())
}

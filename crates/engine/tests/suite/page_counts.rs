use std::error::Error;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::Wait;
use sift_engine::engine::{Engine, Options};
use sift_engine::home::Home;
use sift_engine::reply::{MOST_DOCUMENTS_NAMED, Textless};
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
}

fn note(number: u64) -> String {
    format!("---\npages: 2\npages_without_text: 1\n---\n\nNote {number}.\n")
}

fn whole(number: u64) -> String {
    format!("---\npages: 2\n---\n\nNote {number}.\n")
}

fn ticked(ticks: Ticks, chosen: Options, note: fn(u64) -> String) -> Result<Ticked, Box<dyn Error>> {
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
    Ok(Ticked { rig, clock, engine })
}

const fn all(documents: u64) -> Textless {
    Textless { documents, pages: documents, named: Vec::new(), whole: true, fault: None }
}

impl Ticked {
    fn look(&self, step: Duration) -> Result<Textless, Box<dyn Error>> {
        self.clock.tick(step);
        let found = textless(&self.engine);
        self.clock.tick(Duration::ZERO);
        found
    }
}

fn textless(engine: &Engine) -> Result<Textless, Box<dyn Error>> {
    Ok(status(engine)?.collections.into_iter().next().ok_or("a collection")?.textless)
}

fn unnamed(found: Textless) -> Textless {
    Textless { named: Vec::new(), ..found }
}

#[test]
fn the_pages_without_text_are_counted_whole_though_no_time_is_left_to_name_the_documents() -> Tested {
    let kit = ticked(Ticks::Engine, options(), note)?;
    let late = kit.look(TOO_LATE)?;
    assert_eq!((late.named.len(), unnamed(late)), (1, all(NOTES)));
    let calm = kit.look(Duration::ZERO)?;
    assert_eq!((calm.named.len(), unnamed(calm)), (MOST_DOCUMENTS_NAMED, all(NOTES)));
    Ok(())
}

fn hurried() -> Options {
    let mut chosen = options();
    chosen.deadline = Duration::from_millis(150);
    chosen
}

#[test]
fn a_collection_without_such_pages_is_told_so_without_reading_a_row_of_its_pages() -> Tested {
    let kit = ticked(Ticks::EngineAndDisk, hurried(), whole)?;
    assert_eq!(kit.look(BEFORE_A_READ)?, all(0));
    Ok(())
}

#[test]
fn the_counts_stand_and_say_why_when_the_documents_cannot_be_named() -> Tested {
    let kit = ticked(Ticks::EngineAndDisk, hurried(), note)?;
    let found = kit.look(BEFORE_A_READ)?;
    let fault = found.fault.clone().ok_or("a reason")?;
    assert!(fault.contains("pages") && fault.ends_with("passed its deadline"), "{fault}");
    assert_eq!(unnamed(found), Textless { fault: Some(fault), ..all(NOTES) });
    assert_eq!(unnamed(kit.look(Duration::ZERO)?), all(NOTES));
    Ok(())
}

#[test]
fn counts_that_a_damaged_file_took_are_told_as_not_whole_until_the_next_sync() -> Tested {
    let kit = ticked(Ticks::Engine, options(), note)?;
    let Ticked { rig, engine, .. } = kit;
    drop(engine);
    let pages = rig.dir.path().join("home").join("stores").join("notes").join("pages");
    for layer in fs::read_dir(&pages)? {
        fs::write(layer?.path(), b"no layer of pages")?;
    }
    let opened = rig.engine()?;
    assert_eq!(textless(&opened)?, Textless { whole: false, ..all(0) });
    sync(&opened, &[], Wait::Words)?;
    settled(&opened);
    assert_eq!(unnamed(textless(&opened)?), all(NOTES));
    Ok(())
}

#[test]
fn the_pictures_that_a_bound_left_out_are_counted() -> Tested {
    let rig = Rig::new()?;
    let note = "---\npages: 2\npages_without_text: 1\npictures_left_out: 3\n---\n\nA report.\n";
    let folder = rig.folder("notes", &[("a.md", note), ("b.md", &note.replace("report", "plan"))])?;
    rig.add("notes", &folder)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Words)?;
    let detail = status(&engine)?.collections.pop().ok_or("a collection")?;
    assert_eq!((detail.pages.left_out, detail.textless.pages), (6, 2));
    Ok(())
}

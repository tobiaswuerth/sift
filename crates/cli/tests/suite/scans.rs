use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};
use sift_testkit::encoder::Fake;
use sift_testkit::reader::{PageLot, ReaderFake, being_written, whole};
use sift_testkit::reading_models::lay_stubs;
use sift_testkit::scan::{one_by_one, scanned};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving as AgentElsewhere;

use crate::hanging::{Serving, TOKEN, assert_stopped_with, door_of, files, syncing};
use crate::rig::{Sandbox, Tested, at, json, quiet, sandbox, set_package, sift, text, waited};

const TAKEN_UP: &str = "a reading that was under way was called back and goes on with this sync";
const ONE_LEFT: &str = "1 document is held until its last page is read; the reading goes on in the engine";

struct ScanShelf {
    kit: Sandbox,
    folder: PathBuf,
    fake: Arc<ReaderFake>,
    agent: AgentElsewhere,
    serving: Option<Serving>,
}

impl Drop for ScanShelf {
    fn drop(&mut self) {
        quiet(&self.kit.home).ok();
        self.serving.take();
    }
}

impl ScanShelf {
    fn new() -> Result<Self, Box<dyn Error>> {
        let kit = sandbox()?;
        let (folder, fake) = (kit.root.join("scans"), Arc::new(one_by_one()));
        fs::create_dir_all(&folder)?;
        json(&sift(&kit.home, &["add", "scans", &text(&folder)])?)?;
        let mut script = WorkerScript::new(Fake::new("m"));
        script.reader = Some(Arc::clone(&fake));
        let agent = AgentElsewhere::local(TOKEN, script)?;
        Ok(Self { kit, folder, fake, agent, serving: None })
    }

    fn serve(&mut self) -> Tested {
        self.serving = Some(Serving::begin(&self.kit, &self.agent)?);
        Ok(())
    }

    fn set_reader(&self) -> Tested {
        let models = self.kit.root.join("reader");
        lay_stubs(&files(), &models, "one")?;
        Ok(set_package(&self.kit.home, "reader", &text(&models))?)
    }

    fn put(&self, file: &str, picture: &str, lot: PageLot) -> Tested {
        self.fake.page(picture, 1, lot)?;
        Ok(fs::write(self.folder.join(file), scanned(picture)?)?)
    }

    fn said(&self, call: &[&str]) -> Result<Value, Box<dyn Error>> {
        json(&sift(&self.kit.home, call)?)
    }

    fn synced(&self) -> Result<Value, Box<dyn Error>> {
        Ok(at(&self.said(&["sync"])?, "/synced/0"))
    }

    fn begun(&self, said: &[&str]) -> Result<Value, Box<dyn Error>> {
        let _syncing = syncing(&self.kit.home)?;
        waited(|| self.pages().is_ok_and(|pages| at(&pages, "/said") == json!(said)));
        Ok(at(&self.said(&["status"])?, "/collections/0"))
    }

    fn pages(&self) -> Result<Value, Box<dyn Error>> {
        Ok(at(&self.said(&["status"])?, "/collections/0/pages"))
    }

    fn assert_comes_to_say(&self, said: &str) -> Tested {
        waited(|| self.pages().is_ok_and(|pages| at(&pages, "/said") == json!([said])));
        assert_eq!(at(&self.pages()?, "/said"), json!([said]));
        Ok(())
    }

    fn found(&self, word: &str) -> Result<Vec<Value>, Box<dyn Error>> {
        let hits = at(&self.said(&["search", word])?, "/hits").as_array().cloned().unwrap_or_default();
        Ok(hits.iter().map(|hit| json!([hit.get("at"), hit.get("newer")])).collect())
    }
}

fn hit(at: &str) -> Value {
    json!([at, null])
}

#[test]
fn notes_are_found_before_the_scans_beside_them_are_read_and_a_sync_ends_once_all_have_entered() -> Tested {
    let mut shelf = ScanShelf::new()?;
    shelf.set_reader()?;
    fs::write(shelf.folder.join("note.md"), "the ferry leaves at noon")?;
    shelf.put("a.bmp", "a.bmp", PageLot::Held(whole("the lighthouse at dusk")))?;
    shelf.serve()?;
    let begun = shelf.begun(&[ONE_LEFT])?;
    assert_eq!((at(&begun, "/documents"), at(&begun, "/syncing")), (json!(1), json!("reading pages")));
    assert_eq!((at(&begun, "/pages/held_documents"), at(&begun, "/pages/pages_left")), (json!(1), json!(1)));
    assert_eq!((shelf.found("ferry")?, shelf.found("lighthouse")?), (vec![hit("scans/note.md:1-1")], Vec::new()));
    assert_eq!(at(&shelf.pages()?, "/said"), json!([ONE_LEFT]));
    let home = shelf.kit.home.clone();
    let waiting = std::thread::spawn(move || sift(&home, &["sync"]));
    waited(|| {
        shelf.fake.let_go("a.bmp", 1);
        waiting.is_finished()
    });
    let whole = at(&json(&waiting.join().map_err(|_panicked| "the caller broke off")??)?, "/synced/0");
    assert_eq!((at(&whole, "/state"), at(&whole, "/fault")), (json!("done"), Value::Null));
    assert_eq!(at(&whole, "/pages/held_documents").as_u64().unwrap_or(0), 0);
    assert_eq!(shelf.found("lighthouse")?, [hit("scans/a.bmp:1-1")]);
    Ok(())
}

#[test]
fn a_changed_scan_answers_with_its_older_version_that_names_the_held_one_until_that_is_read() -> Tested {
    let mut shelf = ScanShelf::new()?;
    shelf.set_reader()?;
    shelf.put("a.bmp", "a.bmp", PageLot::Read(whole("the lighthouse in winter")))?;
    shelf.serve()?;
    shelf.synced()?;
    assert_eq!(shelf.found("lighthouse")?, [hit("scans/a.bmp:1-1")]);
    shelf.put("a.bmp", "b.bmp", PageLot::Held(whole("the lighthouse in summer")))?;
    shelf.begun(&[ONE_LEFT])?;
    let older = json!(["scans/a.bmp:1-1", "held until its pages are read"]);
    assert_eq!((shelf.found("winter")?, shelf.found("summer")?), (vec![older], Vec::new()));
    shelf.fake.let_go("b.bmp", 1);
    waited(|| shelf.found("summer").is_ok_and(|found| found == [hit("scans/a.bmp:1-1")]));
    assert_eq!(shelf.found("winter")?, Vec::<Value>::new());
    Ok(())
}

#[test]
fn a_sync_asked_for_while_a_scan_is_read_takes_the_reading_up_again_finds_new_files_and_reads_nothing_twice() -> Tested
{
    let mut shelf = ScanShelf::new()?;
    shelf.set_reader()?;
    shelf.put("b.bmp", "b.bmp", PageLot::Held(whole("the harbour")))?;
    shelf.serve()?;
    shelf.begun(&[ONE_LEFT])?;
    assert_eq!(being_written(&shelf.fake, 1), ["b.bmp page 1"]);
    fs::write(shelf.folder.join("note.md"), "the ferry leaves at noon")?;
    let again = shelf.begun(&[TAKEN_UP, ONE_LEFT])?;
    assert_eq!((at(&again, "/documents"), shelf.found("ferry")?.len()), (json!(1), 1));
    shelf.put("b.bmp", "b.bmp", PageLot::Read(whole("the harbour")))?;
    shelf.synced()?;
    assert_eq!(shelf.found("harbour")?.len(), 1);
    assert_eq!(shelf.fake.asked(0), ["b.bmp page 1"], "the page is laid out once");
    Ok(())
}

#[test]
fn scans_stay_held_with_the_reason_while_the_agent_of_the_model_turns_the_engine_away_and_are_read_once_it_serves()
-> Tested {
    let mut shelf = ScanShelf::new()?;
    shelf.set_reader()?;
    shelf.put("a.bmp", "a.bmp", PageLot::Read(whole("the lighthouse")))?;
    let locked_out = door_of(&shelf.agent).replace(TOKEN, "another");
    shelf.serving = Some(Serving::at(&shelf.kit, &locked_out)?);
    let output = sift(&shelf.kit.home, &["sync"])?;
    let away = at(&serde_json::from_slice(&output.stdout)?, "/synced/0");
    let why = at(&away, "/pages/why");
    let why = why.as_str().ok_or("a reason")?;
    let said = format!("1 document is held until its last page is read; the reading ended: {why}");
    assert_eq!((at(&away, "/pages/said"), at(&away, "/added")), (json!([said]), json!(0)));
    assert_eq!((at(&away, "/fault"), output.status.code()), (json!(format!("pages: {why}")), Some(1)));
    shelf.assert_comes_to_say(&said)?;
    quiet(&shelf.kit.home)?;
    shelf.serving.take();
    shelf.serve()?;
    assert_eq!(at(&shelf.synced()?, "/pages/entered/read"), json!(1));
    assert_eq!(shelf.found("lighthouse")?, [hit("scans/a.bmp:1-1")]);
    Ok(())
}

#[test]
fn scans_enter_with_the_text_they_have_while_no_reading_model_is_set_and_are_read_once_one_is() -> Tested {
    let mut shelf = ScanShelf::new()?;
    shelf.put("a.bmp", "a.bmp", PageLot::Read(whole("the lighthouse")))?;
    shelf.serve()?;
    let synced = shelf.synced()?;
    let unset = "1 page of 1 document is not read, as no reading model is set: `sift setup` brings one";
    assert_eq!((at(&synced, "/added"), at(&synced, "/pages/said")), (json!(1), json!([unset])));
    assert_eq!(at(&synced, "/pages/entered_unread"), json!({ "documents": 1, "pages": 1 }));
    assert_eq!(at(&synced, "/pages/state"), json!("no reading model is set"));
    assert_eq!((at(&synced, "/pages/held_documents"), at(&synced, "/fault")), (json!(0), Value::Null));
    assert_eq!(at(&shelf.pages()?, "/said"), json!([unset]));
    shelf.set_reader()?;
    let idle = "1 page of 1 document is not read yet: `sift sync` reads on";
    assert_eq!(at(&shelf.pages()?, "/said"), json!([idle]));
    let read = shelf.synced()?;
    assert_eq!((at(&read, "/changed"), at(&read, "/pages/entered/read")), (json!(0), json!(1)));
    let pages = shelf.pages()?;
    let counted = ["/held_documents", "/read", "/refused"].map(|figure| at(&pages, figure));
    assert_eq!(counted, [json!(0), json!(1), json!(0)]);
    assert_eq!(shelf.found("lighthouse")?, [hit("scans/a.bmp:1-1")]);
    Ok(())
}

#[test]
fn a_stop_while_a_scan_is_read_says_what_it_cut_off_and_the_next_sync_goes_on() -> Tested {
    let mut shelf = ScanShelf::new()?;
    shelf.set_reader()?;
    fs::write(shelf.folder.join("note.md"), "the ferry leaves at noon")?;
    shelf.put("b.bmp", "b.bmp", PageLot::Held(whole("the harbour")))?;
    shelf.serve()?;
    shelf.begun(&[ONE_LEFT])?;
    assert_eq!(being_written(&shelf.fake, 1), ["b.bmp page 1"]);
    let note = |invoked: &str| format!("pages were still being read: `{invoked} sync` goes on with them");
    assert_stopped_with(&shelf.kit, shelf.serving.take().ok_or("an engine")?, note)?;
    shelf.put("b.bmp", "b.bmp", PageLot::Read(whole("the harbour")))?;
    shelf.serve()?;
    let left = "1 document is held until its last page is read; `sift sync` goes on with it";
    shelf.assert_comes_to_say(left)?;
    let synced = shelf.synced()?;
    assert_eq!((at(&synced, "/unchanged"), at(&synced, "/pages/entered/read")), (json!(1), json!(1)));
    assert_eq!(shelf.found("harbour")?.len(), 1);
    assert_eq!(shelf.fake.asked(0), ["b.bmp page 1"], "the page is laid out once");
    Ok(())
}

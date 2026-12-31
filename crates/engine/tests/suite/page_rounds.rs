use std::error::Error;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use sift_core::time::Clock;
use sift_engine::access::Granted;
use sift_engine::call::Call;
use sift_engine::config::ModelChoice;
use sift_engine::engine::{Engine, Options};
use sift_engine::page_reply::PagesReading;
use sift_engine::reply::{SyncPhase, Synced};
use sift_proto::worker::ModelKind;
use sift_store::files::Files;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::memory::{stalled_read, stalled_write};
use sift_testkit::reader::{PageLot, whole};
use sift_testkit::scan::{copy_folder, scanned};
use sift_testkit::worker::{Serving, serving_all_but};

use crate::asking::taking_up;
use crate::relay::Relay;
use crate::rig::{Tested, Wait, listed, status};
use crate::scans::{
    Remembered, Scans, detail, held_scans, only, read_out, reading_alone, remembering, scans_on, text_of, waits,
};

const LOOKS_WHILE_THE_READER_IS_HELD: usize = 100;
const CUT: &str = "the engine stopped while a sync was running: run `sift sync` again to finish it";

type Waiter = std::thread::JoinHandle<Result<Synced, String>>;

fn waiting(engine: &Arc<Engine>, wait: Wait) -> Waiter {
    let asking = Arc::clone(engine);
    std::thread::spawn(move || only(&asking, "scans", wait).map_err(|failure| failure.to_string()))
}

fn heard(waiter: Waiter) -> Result<Synced, String> {
    waiter.join().map_err(|_broke| "the caller broke off".to_owned())?
}

#[test]
fn whoever_waits_for_pages_hears_what_failed_in_the_sync_that_took_the_reading_up() -> Tested {
    let scans = Scans::new()?;
    let folder = scans.collection("scans", &["a.bmp"])?;
    fs::write(folder.join("gone.md"), "amber cedar")?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = Arc::new(scans.engine()?);
    let waiter = waiting(&engine, Wait::Pages);
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    fs::write(folder.join("broken.pdf"), "no pdf at all")?;
    fs::write(folder.join("new.md"), "fjord garnet")?;
    fs::write(folder.join("b.bmp"), scanned("b.bmp")?)?;
    scans.lot("b.bmp", PageLot::Read(whole(&text_of("b.bmp"))))?;
    fs::remove_file(folder.join("gone.md"))?;
    let second = taking_up(&engine, "scans", Granted::Everything)?;
    assert_eq!((second.failures, second.removed), (1, 1));
    scans.answer_all(&["a.bmp"])?;
    let told = heard(waiter)?;
    assert_eq!((told.failures, told.failed, told.removed), (1, second.failed, 1));
    assert_eq!((told.added, told.pages.entered.read), (2, 2), "the note that is gone and the first scan, no new file");
    Ok(())
}

fn half_read_before(remembered: &Remembered) -> Result<PathBuf, Box<dyn Error>> {
    let Remembered { scans, files } = remembered;
    let folder = scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    let engine = scans.engine()?;
    only(&engine, "scans", Wait::Meaning)?;
    let laid_out = |path: &PathBuf| path.parent().is_some_and(|layers| layers.ends_with("pages"));
    until(|| files.faults.paths().iter().any(laid_out));
    engine.close()?;
    read_out(scans);
    Ok(folder)
}

#[test]
fn whoever_waits_for_the_meaning_waits_on_while_passages_of_their_sync_are_not_encoded() -> Tested {
    let unable = |script| serving_all_but(ModelKind::Embedding, "this machine cannot run the encoder", "tok", script);
    let remembered = remembering(scans_on(Fake::new("m"), unable)?)?;
    let folder = half_read_before(&remembered)?;
    let Remembered { scans, files } = remembered;
    fs::write(folder.join("note.md"), "amber cedar delta ember")?;
    let relay = Relay::to("127.0.0.1:1")?;
    relay.cut();
    scans.rig.serve(&format!("tok@{}", relay.address))?;
    let set = scans.rig.home.read()?;
    copy_folder(files.as_ref(), set.model.package().ok_or("an embedding model")?)?;
    let certificate = set.agent_certificate.ok_or("a certificate")?;
    files.write(&certificate, &fs::read(&certificate)?)?;
    let pulse: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
    let engine = Arc::new(scans.engine_with(Options { pulse, ..scans.options()? })?);
    let entering = stalled_write(&files.faults, ".lex");
    let [sieve, opening] = [(); 2].map(|()| stalled_read(&files.faults, "pages/"));
    let waiter = waiting(&engine, Wait::Pages);
    until(|| sieve.met());
    sieve.end();
    until(|| entering.met() && opening.met());
    entering.end();
    until(|| listed(&engine).is_ok_and(|all| all.iter().any(|each| each.syncing == Some(SyncPhase::Meaning))));
    only(&engine, "scans", Wait::Nothing)?;
    for _ in 0..LOOKS_WHILE_THE_READER_IS_HELD {
        status(&engine)?;
        assert!(!waiter.is_finished(), "its passage is not encoded");
    }
    opening.end();
    waits(&engine, "scans", |pages| pages.taken_up);
    engine.call(&Call::Stop)?;
    let told = heard(waiter)?;
    assert_eq!((told.fault.as_deref(), told.passages, told.encoded), (Some(CUT), 1, 0), "it still waited");
    scans.fake.end();
    Ok(())
}

#[test]
fn a_fault_of_the_encoding_is_still_told_when_another_sync_takes_the_reading_up() -> Tested {
    let fake = Fake::with("m", Manner { failing_at: Some(0), ..Manner::default() });
    let scans = scans_on(fake, |script| Serving::with("tok", script))?;
    let folder = scans.collection("scans", &["a.bmp"])?;
    fs::write(folder.join("note.md"), "amber cedar delta ember")?;
    scans.rig.model()?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = Arc::new(scans.engine()?);
    let waiter = waiting(&engine, Wait::Pages);
    let failed = "meaning: the fake encoder was told to fail, at call 0";
    reading_alone(&engine);
    only(&engine, "scans", Wait::Nothing)?;
    waits(&engine, "scans", |pages| pages.taken_up);
    scans.answer_all(&["a.bmp"])?;
    let told = heard(waiter)?;
    assert_eq!((told.fault.as_deref(), told.pages.entered.read), (Some(failed), 1));
    Ok(())
}

#[test]
fn a_reading_that_its_model_ended_is_told_as_another_model_until_a_sync_reads_with_the_one_set_since() -> Tested {
    let why = "this machine cannot run the reading model";
    let unable = |script| serving_all_but(ModelKind::Reading, why, "tok", script);
    let scans = scans_on(Fake::new("m"), unable)?;
    scans.collection("scans", &["a.bmp"])?;
    scans.reader()?;
    let engine = scans.engine()?;
    let ended = only(&engine, "scans", Wait::Pages)?.pages;
    assert!(matches!(&ended.reading, PagesReading::Ended(said) if said.contains(why)), "{ended:?}");
    assert_eq!(detail(&engine, "scans")?.pages.told.reading, ended.reading);
    scans.reader_of("other")?;
    let replaced = PagesReading::Recalled("another reading model was set: sync again to read with it".to_owned());
    assert_eq!(detail(&engine, "scans")?.pages.told.reading, replaced);
    Ok(())
}

#[test]
fn a_reading_model_taken_out_while_pages_are_read_says_what_the_next_sync_does_and_only_until_one_is_set() -> Tested {
    let scans = Scans::new()?;
    scans.collection("scans", &["a.bmp"])?;
    scans.hold("a.bmp")?;
    scans.reader()?;
    let engine = Arc::new(scans.engine()?);
    let waiter = waiting(&engine, Wait::Pages);
    assert_eq!(scans.fake.asked(1), ["a.bmp page 1"]);
    let mut set = ModelChoice::Without;
    scans.rig.configure(|config| std::mem::swap(&mut config.reader, &mut set))?;
    status(&engine)?;
    let why = "the reading model was taken out of the settings: sync again, and what is held enters without it";
    assert_eq!(heard(waiter)?.pages, held_scans(1, PagesReading::Recalled(why.to_owned())));
    waits(&engine, "scans", |pages| *pages == held_scans(1, PagesReading::Unset));
    scans.rig.configure(|config| config.reader = set)?;
    assert_eq!(detail(&engine, "scans")?.pages.told, held_scans(1, PagesReading::Idle));
    scans.fake.let_go("a.bmp", 1);
    Ok(())
}

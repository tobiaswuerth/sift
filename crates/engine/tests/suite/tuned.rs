use std::fs;
use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::{Call, Wait};
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, Synced};
use sift_engine::tuning::{MODEL_IDLE, Readable};
use sift_testkit::worker::Serving;

use crate::rig::{
    Rig, Tested, Unplugged, answered, converter_program, modelled, options, places, searching, settled, sync,
};

const COMMENT_BYTES: usize = 40_000_000;
const ATTACHED_COMMENT_BYTES: usize = 12 << 20;
const UNDEFINED_LETTER: &[u8] = b"\x81";
const HEAD: &str = "From: ada@example.org\r\nTo: bo@example.org\r\nSubject: ferry\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"cut\"\r\n\r\n";
const LETTER: &str = "From: ada@example.org\r\nTo: bo@example.org\r\nSubject: ferry\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"cut\"\r\n\r\n--cut\r\nContent-Type: text/plain\r\n\r\n\
the letter mentions granite\r\n--cut\r\nContent-Type: text/html\r\n\
Content-Disposition: attachment; filename=\"tide.html\"\r\n\r\n<p>the tide is basalt</p>\r\n--cut--\r\n";

fn converting(rig: &Rig) -> Result<Engine, Box<dyn std::error::Error>> {
    let mut chosen = options();
    chosen.converter = converter_program()?;
    Ok(Engine::open(rig.home.clone(), chosen, Arc::new(Unplugged))?)
}

fn counted(synced: &[Synced]) -> Result<(u64, u64, u64), Box<dyn std::error::Error>> {
    let one = synced.first().ok_or("a sync")?;
    Ok((one.added, one.removed, one.failures))
}

fn switched_off(rig: &Rig, readable: Readable) -> Tested {
    rig.configure(|config| config.tuning.unread.leave(readable))
}

fn switched_on(rig: &Rig, readable: Readable) -> Tested {
    rig.configure(|config| config.tuning.unread.take(readable))
}

#[test]
fn a_family_switched_off_gives_no_document_and_is_read_when_switched_on_again() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("page.html", "<p>amber harbor</p>"), ("plain.txt", "cedar")])?;
    rig.add("notes", &folder)?;
    switched_off(&rig, Readable::Web)?;
    let engine = converting(&rig)?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    switched_on(&rig, Readable::Web)?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    Ok(())
}

#[test]
fn a_rich_text_file_is_left_out_with_word_off_and_read_with_word_on() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("plan.rtf", "{\\rtf1 Harbor plan\\par}"), ("plain.txt", "cedar")])?;
    rig.add("notes", &folder)?;
    switched_off(&rig, Readable::Word)?;
    let engine = converting(&rig)?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    switched_on(&rig, Readable::Word)?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    assert_eq!(places(&answered(&engine, &searching(&["harbor"], &[], 1_000))?), ["notes/plan.rtf:1-1"]);
    Ok(())
}

#[test]
fn a_file_of_a_switched_off_family_inside_a_holder_appears_once_switched_on_without_a_change() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("letter.eml", LETTER)])?;
    rig.add("notes", &folder)?;
    switched_off(&rig, Readable::Web)?;
    let engine = converting(&rig)?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    switched_on(&rig, Readable::Web)?;
    let again = sync(&engine, &[], Wait::Words)?;
    assert_eq!(counted(&again)?, (1, 0, 0));
    assert_eq!(fs::read_to_string(folder.join("letter.eml"))?, LETTER);
    Ok(())
}

#[test]
fn a_memory_cap_changed_while_the_engine_runs_is_taken_up_by_the_next_call() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("small.log", "granite\n")])?;
    rig.add("notes", &folder)?;
    let engine = converting(&rig)?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    rig.configure(|config| config.listen = Some("127.0.0.1:7000".to_owned()))?;
    fs::write(folder.join("second.log"), "basalt\n")?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    rig.configure(|config| config.tuning.convert_memory = 64 << 20)?;
    fs::write(folder.join("large.html"), format!("<p>basalt</p><!-- {} -->", "x".repeat(COMMENT_BYTES)))?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (0, 0, 1));
    rig.configure(|config| config.tuning.convert_memory = 512 << 20)?;
    fs::write(folder.join("third.log"), "cedar\n")?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (2, 0, 0));
    Ok(())
}

#[test]
fn an_attachment_that_breaks_the_memory_cap_is_left_out_alone_until_the_cap_is_raised() -> Tested {
    let rig = Rig::new()?;
    let part = |name: &str, kind: &str, body: &[u8]| {
        let disposition = format!("Content-Disposition: attachment; filename=\"{name}\"");
        [format!("--cut\r\nContent-Type: {kind}\r\n{disposition}\r\n\r\n").as_bytes(), body, b"\r\n"].concat()
    };
    let half = [UNDEFINED_LETTER, "x".repeat(ATTACHED_COMMENT_BYTES / 2).as_bytes()].concat();
    let large = [b"<meta charset=\"windows-1252\"><p>marble</p><!-- ", half.as_slice(), &half, b" -->"].concat();
    let letter = [
        format!("{HEAD}--cut\r\nContent-Type: text/plain\r\n\r\ngranite\r\n").into_bytes(),
        part("first.txt", "text/plain", b"basalt"),
        part("large.html", "text/html", &large),
        part("last.txt", "text/plain", b"quartz"),
        b"--cut--\r\n".to_vec(),
    ];
    let folder = rig.folder("notes", &[])?;
    fs::write(folder.join("letter.eml"), letter.concat())?;
    rig.add("notes", &folder)?;
    rig.configure(|config| config.tuning.convert_memory = 64 << 20)?;
    let engine = converting(&rig)?;
    let first = sync(&engine, &[], Wait::Words)?;
    assert_eq!(counted(&first)?, (3, 0, 1), "{first:?}");
    let found = |word: &str| -> Result<Vec<String>, Box<dyn std::error::Error>> {
        let answer = answered(&engine, &searching(&[word], &[], 1_000))?;
        Ok(places(&answer).into_iter().map(str::to_owned).collect())
    };
    assert_eq!(found("quartz")?, ["notes/letter.eml#last.txt:1-1"]);
    assert_eq!(found("marble")?, Vec::<String>::new());
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (0, 0, 1));
    rig.configure(|config| config.tuning.convert_memory = 512 << 20)?;
    assert_eq!(counted(&sync(&engine, &[], Wait::Words)?)?, (1, 0, 0));
    assert_eq!(found("marble")?, ["notes/letter.eml#large.html:1-1"]);
    Ok(())
}

#[test]
fn a_loaded_model_is_released_after_the_set_idle_time_and_not_before() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("a.txt", "granite ferry")])?;
    rig.add("notes", &folder)?;
    let front = rig.model()?;
    let served = Serving::start(front, "tok", "m")?;
    rig.serve(&format!("tok@{}", served.address))?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    modelled(&engine, |status| matches!(status, ModelStatus::Ready { .. }));
    rig.clock.advance(MODEL_IDLE.saturating_sub(Duration::from_secs(1)));
    engine.rest();
    assert_eq!(model(&engine)?, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    rig.clock.advance(Duration::from_secs(1));
    engine.rest();
    assert_eq!(model(&engine)?, ModelStatus::Unloaded);
    Ok(())
}

#[test]
fn a_changed_idle_time_applies_without_opening_the_engine_again() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("a.txt", "granite ferry")])?;
    rig.add("notes", &folder)?;
    let front = rig.model()?;
    let served = Serving::start(front, "tok", "m")?;
    rig.serve(&format!("tok@{}", served.address))?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    modelled(&engine, |status| matches!(status, ModelStatus::Ready { .. }));
    rig.configure(|config| config.tuning.model_idle = Duration::from_mins(1))?;
    engine.call(&Call::Collections)?;
    rig.clock.advance(Duration::from_mins(1));
    engine.rest();
    assert_eq!(model(&engine)?, ModelStatus::Unloaded);
    Ok(())
}

fn model(engine: &Engine) -> Result<ModelStatus, Box<dyn std::error::Error>> {
    Ok(crate::rig::status(engine)?.model)
}

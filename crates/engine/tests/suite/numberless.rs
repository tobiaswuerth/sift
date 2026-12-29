use std::fs;
use std::sync::Arc;

use sift_engine::access::Rights;
use sift_engine::call::{Call, LeftOutPassages, Syncing, Wait};
use sift_engine::engine::{Engine, call_with};
use sift_engine::reply::{Detail, MOST_WITHOUT_VECTOR_NAMED, Reply, Synced, WithoutVector};
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::report::Skipped;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{
    Gate, PATIENCE, Rig, Tested, Unplugged, answered, gated_options, listed, searching, served_by, settled, status,
};
use crate::tokens::granted;

const NOTES: [(&str, &str); 2] = [("a.md", "amber cedar delta"), ("b.md", "fjord garnet harbor")];
const REASON: &str = "the model gave no vector for a passage: words still find it, meaning does not";

#[test]
fn a_network_caller_gets_the_count_of_passages_without_a_vector_and_the_local_caller_their_files() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let reach = granted(&rig, "wide", &["notes"], Rights { sync: true })?;
    let served = Serving::with("tok", WorkerScript::new(failing()))?;
    served_by(&rig, &served)?;
    let engine = Arc::new(rig.engine()?);
    let call = Call::Sync(Syncing {
        collections: Vec::new(),
        wait: Wait::Meaning,
        patience: PATIENCE,
        left_out: LeftOutPassages::Stay,
    });
    let Reply::Synced(told) = call_with(&engine, &call, &reach)? else { return Err("a sync".into()) };
    let told = told.first().ok_or("a report")?;
    assert_eq!((told.fault.as_deref(), told.encoded, told.numberless, told.failures), (None, 2, 1, 0));
    assert_eq!(told.numberless_files, []);
    let seen = status(&engine)?;
    let last = seen.collections.first().and_then(|each| each.last.as_ref()).ok_or("a finished sync")?;
    let named = Skipped { path: "b.md".to_owned(), reason: REASON.to_owned() };
    assert_eq!((last.numberless, last.numberless_files.clone()), (1, vec![named]));
    let found = answered(&engine, &searching(&["fjord"], &[], 4_000))?;
    assert!(found.hits.iter().any(|hit| hit.at.starts_with("notes/b.md")), "{:?}", found.hits);
    Ok(())
}

fn synced_with(rig: &Rig, model: Fake) -> Result<Synced, Box<dyn std::error::Error>> {
    synced_on(rig, &Serving::with("tok", WorkerScript::new(model))?)
}

fn synced_on(rig: &Rig, served: &Serving) -> Result<Synced, Box<dyn std::error::Error>> {
    served_by(rig, served)?;
    let engine = Arc::new(rig.engine()?);
    let call = Call::Sync(Syncing {
        collections: Vec::new(),
        wait: Wait::Meaning,
        patience: PATIENCE,
        left_out: LeftOutPassages::Stay,
    });
    let Reply::Synced(told) = engine.call(&call)? else { return Err("a sync".into()) };
    settled(&engine);
    Ok(told.into_iter().next().ok_or("a report")?)
}

fn failing() -> Fake {
    Fake::with("m", Manner { numberless: Some("fjord".to_owned()), ..Manner::default() })
}

fn skipped(paths: &[&str]) -> Vec<Skipped> {
    paths.iter().map(|path| Skipped { path: (*path).to_owned(), reason: REASON.to_owned() }).collect()
}

fn shown(engine: &Engine) -> Result<Detail, Box<dyn std::error::Error>> {
    Ok(status(engine)?.collections.into_iter().next().ok_or("the collection is shown")?)
}

#[test]
fn an_engine_started_anew_counts_the_passages_without_a_vector_and_names_every_file_that_holds_one() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[NOTES[0], NOTES[1], ("copy/c.md", NOTES[1].1)])?;
    rig.add("notes", &folder)?;
    rig.model()?;
    let served = Serving::with("tok", WorkerScript::new(failing()))?;
    assert_eq!(synced_on(&rig, &served)?.numberless, 1);
    let named = WithoutVector { named: skipped(&["b.md", "copy/c.md"]), fault: None };
    let first = shown(&rig.engine()?)?;
    assert_eq!((first.last, first.described.numberless, first.without_vector), (None, 1, named.clone()));
    fs::write(folder.join("d.md"), "island juniper")?;
    let later = synced_on(&rig, &served)?;
    assert_eq!((later.encoded, later.numberless), (1, 0));
    let second = shown(&rig.engine()?)?;
    assert_eq!((second.described.numberless, second.without_vector), (1, named));
    fs::remove_file(folder.join("b.md"))?;
    fs::remove_file(folder.join("copy/c.md"))?;
    synced_on(&rig, &served)?;
    let last = shown(&rig.engine()?)?;
    assert_eq!((last.described.numberless, last.without_vector), (0, WithoutVector::default()));
    Ok(())
}

#[test]
fn a_network_caller_reads_the_count_in_the_listing_of_collections_and_no_file() -> Tested {
    let rig = Rig::new()?;
    rig.add("notes", &rig.folder("notes", &NOTES)?)?;
    let reach = granted(&rig, "wide", &["notes"], Rights { sync: false })?;
    assert_eq!(synced_with(&rig, failing())?.numberless, 1);
    let engine = rig.engine()?;
    let Reply::Collections(told) = call_with(&engine, &Call::Collections, &reach)? else { return Err("a list".into()) };
    assert_eq!(told.first().map(|one| one.numberless), Some(1));
    assert!(!format!("{told:?}").contains("b.md"), "{told:?}");
    assert_eq!(listed(&engine)?.first().map(|one| one.numberless), Some(1));
    Ok(())
}

#[test]
fn twenty_of_the_files_with_a_passage_without_a_vector_are_named_and_all_passages_are_counted() -> Tested {
    let rig = Rig::new()?;
    let notes: Vec<[String; 2]> =
        (0..24).map(|number| [format!("n{number:02}.md"), format!("fjord number{}", number / 3)]).collect();
    let notes: Vec<(&str, &str)> = notes.iter().map(|[name, text]| (name.as_str(), text.as_str())).collect();
    rig.add("notes", &rig.folder("notes", &notes)?)?;
    assert_eq!(synced_with(&rig, failing())?.numberless, 8);
    let seen = shown(&rig.engine()?)?;
    let mut named: Vec<&str> = seen.without_vector.named.iter().map(|each| each.path.as_str()).collect();
    named.sort_unstable();
    named.dedup();
    assert_eq!((seen.described.numberless, named.len()), (8, MOST_WITHOUT_VECTOR_NAMED));
    assert_eq!((MOST_WITHOUT_VECTOR_NAMED, seen.without_vector.fault), (20, None));
    Ok(())
}

#[test]
fn a_file_with_two_passages_without_a_vector_is_named_once_and_both_are_counted() -> Tested {
    let rig = Rig::new()?;
    let text = ["# Quay", "fjord amber", "# Pier", "fjord cedar"].join("\n\n");
    rig.add("notes", &rig.folder("notes", &[("long.md", text.as_str())])?)?;
    assert_eq!(synced_with(&rig, failing())?.numberless, 2);
    let seen = shown(&rig.engine()?)?;
    let named = WithoutVector { named: skipped(&["long.md"]), fault: None };
    assert_eq!((seen.described.numberless, seen.without_vector), (2, named));
    Ok(())
}

#[test]
fn a_model_that_fails_too_many_passages_leaves_none_out_and_a_mended_one_encodes_them_all() -> Tested {
    let rig = Rig::new()?;
    let notes: Vec<[String; 2]> =
        (0..=MOST_NUMBERLESS).map(|number| [format!("n{number}.md"), format!("fjord number{number}")]).collect();
    let notes: Vec<(&str, &str)> = notes.iter().map(|[name, text]| (name.as_str(), text.as_str())).collect();
    rig.add("notes", &rig.folder("notes", &notes)?)?;
    let stopped = synced_with(&rig, failing())?;
    let why = stopped.fault.ok_or("a fault")?;
    assert!(
        why.starts_with("meaning: the model gave no vector for more than 100 passages, so none of them is left out"),
        "{why}"
    );
    assert_eq!((stopped.passages, stopped.encoded), (101, 0));
    let mended = synced_with(&rig, Fake::new("m"))?;
    assert_eq!((mended.fault, mended.encoded, mended.numberless), (None, 101, 0));
    Ok(())
}

#[test]
fn the_wish_to_ask_again_for_what_was_left_out_outlives_a_plain_sync_asked_after_it() -> Tested {
    let rig = Rig::new()?;
    rig.add("notes", &rig.folder("notes", &NOTES)?)?;
    assert_eq!(synced_with(&rig, failing())?.numberless, 1);
    let served = Serving::with("tok", WorkerScript::new(Fake::new("m")))?;
    served_by(&rig, &served)?;
    let gate = Gate::closed();
    let engine = Engine::open(rig.home.clone(), gated_options(&rig, Arc::clone(&gate), 1), Arc::new(Unplugged))?;
    for left_out in [LeftOutPassages::Stay, LeftOutPassages::AskedAgain, LeftOutPassages::Stay] {
        let (collections, wait) = (Vec::new(), Wait::Nothing);
        engine.call(&Call::Sync(Syncing { collections, wait, patience: PATIENCE, left_out }))?;
    }
    gate.open();
    settled(&engine);
    assert_eq!((shown(&engine)?.described.numberless, served.asked().len()), (0, 1));
    Ok(())
}

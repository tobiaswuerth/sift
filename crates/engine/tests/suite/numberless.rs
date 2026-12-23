use std::sync::Arc;

use sift_engine::access::Rights;
use sift_engine::call::{Call, Syncing, Wait};
use sift_engine::engine::call_with;
use sift_engine::reply::{Reply, Synced};
use sift_sync::numberless::MOST_NUMBERLESS;
use sift_sync::report::Skipped;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::worker::Serving;

use crate::rig::{PATIENCE, Rig, Tested, answered, searching, status};
use crate::tokens::granted;

const NOTES: [(&str, &str); 2] = [("a.md", "amber cedar delta"), ("b.md", "fjord garnet harbor")];
const REASON: &str = "the model gave no vector for a passage: words still find it, meaning does not";

#[test]
fn a_network_caller_gets_the_count_of_passages_without_a_vector_and_the_local_caller_their_files() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let reach = granted(&rig, "wide", &["notes"], Rights { sync: true })?;
    let model = Fake::with("m", Manner { numberless: Some("fjord".to_owned()), ..Manner::default() });
    let served = Serving::with(rig.model()?, "tok", model)?;
    rig.serve(&format!("tok@{}", served.address))?;
    let engine = Arc::new(rig.engine()?);
    let call = Call::Sync(Syncing { collections: Vec::new(), wait: Wait::Meaning, patience: PATIENCE });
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
    let served = Serving::with(rig.model()?, "tok", model)?;
    rig.serve(&format!("tok@{}", served.address))?;
    let engine = Arc::new(rig.engine()?);
    let call = Call::Sync(Syncing { collections: Vec::new(), wait: Wait::Meaning, patience: PATIENCE });
    let Reply::Synced(told) = engine.call(&call)? else { return Err("a sync".into()) };
    Ok(told.into_iter().next().ok_or("a report")?)
}

#[test]
fn a_model_that_fails_too_many_passages_leaves_none_out_and_a_mended_one_encodes_them_all() -> Tested {
    let rig = Rig::new()?;
    let notes: Vec<[String; 2]> =
        (0..=MOST_NUMBERLESS).map(|number| [format!("n{number}.md"), format!("fjord number{number}")]).collect();
    let notes: Vec<(&str, &str)> = notes.iter().map(|[name, text]| (name.as_str(), text.as_str())).collect();
    rig.add("notes", &rig.folder("notes", &notes)?)?;
    let failing = Fake::with("m", Manner { numberless: Some("fjord".to_owned()), ..Manner::default() });
    let stopped = synced_with(&rig, failing)?;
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

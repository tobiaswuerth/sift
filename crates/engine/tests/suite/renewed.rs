use std::io;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_engine::access::Rights;
use sift_engine::call::Wait;
use sift_engine::engine::{Engine, call_with};
use sift_engine::reply::{ModelStatus, Reply, SyncPhase};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, answered, listed, searching, settled, status, sync, syncing};
use crate::tokens::scoped;

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];
const TRIED: &str = "meaning: the model failed on the same batch 3 times, though it was started anew in between: what is \
                     encoded is kept and the next sync goes on from there (";
const ANEW: &str = "; the model has ended and is started anew by the next call that needs it";
const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";

struct Faulty {
    _rig: Rig,
    engine: Arc<Engine>,
    served: Serving,
}

fn faulty(manner: Manner) -> Result<Faulty, Box<dyn std::error::Error>> {
    served(|front| Serving::with(front, "tok", Fake::with("m", manner)))
}

fn served(serving: impl FnOnce(ContentHash) -> io::Result<Serving>) -> Result<Faulty, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let served = serving(rig.model()?)?;
    rig.serve(&format!("tok@{}", served.address))?;
    let engine = Arc::new(rig.engine()?);
    Ok(Faulty { _rig: rig, engine, served })
}

#[test]
fn a_worker_that_fails_one_batch_is_started_anew_and_the_sync_ends_done_with_every_passage_encoded() -> Tested {
    let faulty = faulty(Manner { failing_at: Some(0), ..Manner::default() })?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let report = synced.first().ok_or("a report")?;
    assert_eq!((report.phase, report.fault.clone(), report.restarts), (SyncPhase::Done, None, 1));
    assert_eq!(faulty.served.asked().len(), 2);
    let held: Vec<[u64; 2]> = listed(&faulty.engine)?.iter().map(|each| [each.passages, each.encoded]).collect();
    assert_eq!(held, [[3, 3]]);
    assert_eq!(status(&faulty.engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    Ok(())
}

#[test]
fn a_sync_tells_how_many_passages_got_their_vector_only_at_the_second_try() -> Tested {
    let faulty = faulty(Manner { passing: Some("fjord".to_owned()), ..Manner::default() })?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let told = synced.first().map(|one| (one.fault.clone(), one.encoded, one.numberless, one.retaken, one.restarts));
    assert_eq!(told, Some((None, 3, 0, 1, 0)));
    let reach = scoped(&["notes"], Rights { sync: true });
    let again = call_with(&faulty.engine, &syncing(&[], Wait::Meaning), &reach)?;
    let Reply::Synced(calm) = again else { return Err(format!("a sync was answered with {again:?}").into()) };
    assert_eq!(calm.first().map(|one| (one.encoded, one.retaken)), Some((0, 0)));
    Ok(())
}

#[test]
fn a_worker_that_fails_the_same_batch_every_time_ends_the_sync_after_three_tries_and_shows_as_failed() -> Tested {
    let faulty = faulty(Manner { failing_from: Some(0), ..Manner::default() })?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let report = synced.first().ok_or("a report")?;
    let fault = report.fault.clone().ok_or("a fault")?;
    assert_eq!((fault.get(..TRIED.len()), report.restarts), (Some(TRIED), 2));
    assert_eq!(faulty.served.asked().len(), 3);
    let held: Vec<[u64; 2]> = listed(&faulty.engine)?.iter().map(|each| [each.passages, each.encoded]).collect();
    assert_eq!(held, [[3, 0]]);
    let ModelStatus::Failed(said) = status(&faulty.engine)?.model else { return Err("a failed model".into()) };
    assert_eq!(said.get(said.len().saturating_sub(ANEW.len())..), Some(ANEW));
    Ok(())
}

#[test]
fn a_caller_on_a_network_is_told_how_often_the_model_was_started_anew_but_not_the_runtimes_sentence() -> Tested {
    let faulty = faulty(Manner { failing_from: Some(0), ..Manner::default() })?;
    let reach = scoped(&["notes"], Rights { sync: true });
    let reply = call_with(&faulty.engine, &syncing(&[], Wait::Meaning), &reach)?;
    let Reply::Synced(synced) = reply else { return Err(format!("a sync was answered with {reply:?}").into()) };
    let told: Vec<(Option<&str>, u64)> = synced.iter().map(|one| (one.fault.as_deref(), one.restarts)).collect();
    assert_eq!(told, [(Some(UNTOLD), 2)]);
    Ok(())
}

#[test]
fn a_worker_that_hangs_up_is_replaced_and_a_search_it_leaves_says_so() -> Tested {
    let Faulty { _rig, engine, served: _served } = served(|front| Serving::cutting(front, "tok", Fake::new("m"), 1))?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    settled(&engine);
    let cut = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    let told = "meaning was left out, as the model did not answer: the words were searched; search again, and look at `sift status` if this stays";
    assert!(cut.partial.as_deref().is_some_and(|note| note.starts_with(told)), "{cut:?}");
    Ok(())
}

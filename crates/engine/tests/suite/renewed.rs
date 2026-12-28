use std::io;
use std::sync::Arc;

use sift_engine::access::Rights;
use sift_engine::call::Wait;
use sift_engine::engine::{Engine, call_with};
use sift_engine::reply::{Reply, SyncPhase};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{Rig, Tested, answered, listed, searching, served_by, settled, sync, syncing};
use crate::tokens::scoped;

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];
const TRIED: &str = "meaning: the model failed on the same batch 3 times, though it was started anew in between: what is \
                     encoded is kept and the next sync goes on from there (";
const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";

struct Faulty {
    _rig: Rig,
    engine: Arc<Engine>,
    served: Serving,
}

fn faulty(manner: Manner) -> Result<Faulty, Box<dyn std::error::Error>> {
    served(|| Serving::with("tok", WorkerScript::new(Fake::with("m", manner))))
}

fn served(serving: impl FnOnce() -> io::Result<Serving>) -> Result<Faulty, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    rig.model()?;
    let served = serving()?;
    served_by(&rig, &served)?;
    let engine = Arc::new(rig.engine()?);
    Ok(Faulty { _rig: rig, engine, served })
}

#[test]
fn a_worker_that_refuses_a_batch_is_not_asked_again_and_the_sync_says_why() -> Tested {
    let faulty = faulty(Manner { failing_at: Some(0), ..Manner::default() })?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let report = synced.first().ok_or("a report")?;
    let refused = "meaning: the fake encoder was told to fail, at call 0".to_owned();
    assert_eq!((report.phase, report.fault.clone(), report.restarts), (SyncPhase::Done, Some(refused), 0));
    assert_eq!(faulty.served.asked().len(), 1);
    let held: Vec<[u64; 2]> = listed(&faulty.engine)?.iter().map(|each| [each.passages, each.encoded]).collect();
    assert_eq!(held, [[3, 0]]);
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
fn a_worker_that_fails_the_same_batch_every_time_ends_the_sync_after_three_tries_and_says_why() -> Tested {
    let faulty = faulty(Manner { ending_at: Some(0), ..Manner::default() })?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let report = synced.first().ok_or("a report")?;
    let fault = report.fault.clone().ok_or("a fault")?;
    assert_eq!((fault.get(..TRIED.len()), report.restarts), (Some(TRIED), 2));
    assert_eq!(faulty.served.asked().len(), 3);
    let held: Vec<[u64; 2]> = listed(&faulty.engine)?.iter().map(|each| [each.passages, each.encoded]).collect();
    assert_eq!(held, [[3, 0]]);
    Ok(())
}

#[test]
fn a_caller_on_a_network_is_told_how_often_the_model_was_started_anew_but_not_the_runtimes_sentence() -> Tested {
    let faulty = faulty(Manner { ending_at: Some(0), ..Manner::default() })?;
    let reach = scoped(&["notes"], Rights { sync: true });
    let reply = call_with(&faulty.engine, &syncing(&[], Wait::Meaning), &reach)?;
    let Reply::Synced(synced) = reply else { return Err(format!("a sync was answered with {reply:?}").into()) };
    let told: Vec<(Option<&str>, u64)> = synced.iter().map(|one| (one.fault.as_deref(), one.restarts)).collect();
    assert_eq!(told, [(Some(UNTOLD), 2)]);
    Ok(())
}

#[test]
fn a_worker_that_hangs_up_is_replaced_and_a_search_it_leaves_says_so() -> Tested {
    let Faulty { _rig, engine, served: _served } =
        served(|| Serving::cutting("tok", WorkerScript::new(Fake::new("m")), 2))?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    settled(&engine);
    let cut = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    let told = "meaning was left out, as the model did not answer: the words were searched; search again, and look at `sift status` if this stays";
    assert!(cut.partial.as_deref().is_some_and(|note| note.starts_with(told)), "{cut:?}");
    Ok(())
}

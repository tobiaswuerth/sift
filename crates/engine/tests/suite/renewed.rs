use std::io;
use std::sync::Arc;

use sift_core::held::Asker;
use sift_core::num::wide;
use sift_engine::access::Rights;
use sift_engine::call::Call;
use sift_engine::engine::{Engine, call_with};
use sift_engine::reply::{Reply, SyncPhase};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::worker::Serving;

use crate::rig::{PATIENCE, Rig, Tested, Wait, answered, listed, searching, served_by, settled, sync, syncing};
use crate::tokens::scoped;

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];

const ONE_NOTE: [(&str, &str); 1] = [(
    "all.md",
    "# a\n\namber cedar delta ember\n\n# b\n\nfjord garnet harbor island\n\n# c\n\njuniper kelp lantern meadow\n",
)];

const ONE_CALL_AND_ONE: u64 = 65;

struct Faulty {
    _rig: Rig,
    engine: Arc<Engine>,
    served: Serving,
}

fn faulty(notes: &[(&str, &str)], manner: Manner) -> Result<Faulty, Box<dyn std::error::Error>> {
    served(notes, || Serving::with("tok", WorkerScript::new(Fake::with("m", manner))))
}

fn served(
    notes: &[(&str, &str)],
    serving: impl FnOnce() -> io::Result<Serving>,
) -> Result<Faulty, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", notes)?;
    rig.add("notes", &folder)?;
    rig.model()?;
    let served = serving()?;
    served_by(&rig, &served)?;
    let engine = Arc::new(rig.engine()?);
    Ok(Faulty { _rig: rig, engine, served })
}

#[test]
fn a_worker_that_refuses_a_batch_is_not_asked_again_and_the_sync_says_why() -> Tested {
    let faulty = faulty(&ONE_NOTE, Manner { failing_at: Some(0), ..Manner::default() })?;
    faulty.engine.call(&Call::Load(PATIENCE))?;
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
    let faulty = faulty(&NOTES, Manner { passing: Some("fjord".to_owned()), ..Manner::default() })?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let told = synced.first().map(|one| (one.fault.clone(), one.encoded, one.numberless, one.retaken, one.restarts));
    assert_eq!(told, Some((None, 3, 0, 1, 0)));
    let reach = scoped(&["notes"], Rights { sync: true });
    let again = call_with(&faulty.engine, &syncing(&[], Wait::Meaning), &reach, &Asker::default())?;
    let Reply::Synced(calm) = again else { return Err(format!("a sync was answered with {again:?}").into()) };
    assert_eq!(calm.first().map(|one| (one.encoded, one.retaken)), Some((0, 0)));
    Ok(())
}

#[test]
fn a_worker_that_ends_on_every_passage_leaves_each_out_of_meaning_and_the_sync_ends_well() -> Tested {
    let faulty = faulty(&ONE_NOTE, Manner { ending_at: Some(0), ..Manner::default() })?;
    faulty.engine.call(&Call::Load(PATIENCE))?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let report = synced.first().ok_or("a report")?;
    let asked = faulty.served.asked().len();
    assert_eq!((report.fault.as_deref(), report.numberless, report.restarts, asked), (None, 3, 7, 7));
    let held: Vec<[u64; 2]> = listed(&faulty.engine)?.iter().map(|each| [each.passages, each.encoded]).collect();
    assert_eq!(held, [[3, 3]]);
    Ok(())
}

#[test]
fn a_caller_on_a_network_is_told_how_often_the_model_was_started_anew() -> Tested {
    let faulty = faulty(&ONE_NOTE, Manner { ending_at: Some(0), ..Manner::default() })?;
    faulty.engine.call(&Call::Load(PATIENCE))?;
    let reach = scoped(&["notes"], Rights { sync: true });
    let reply = call_with(&faulty.engine, &syncing(&[], Wait::Meaning), &reach, &Asker::default())?;
    let Reply::Synced(synced) = reply else { return Err(format!("a sync was answered with {reply:?}").into()) };
    let told: Vec<(Option<&str>, u64)> = synced.iter().map(|one| (one.fault.as_deref(), one.restarts)).collect();
    assert_eq!(told, [(None, 7)]);
    Ok(())
}

#[test]
fn two_calls_in_flight_when_their_worker_ends_count_as_one_restart() -> Tested {
    let sections: Vec<String> =
        (0..ONE_CALL_AND_ONE).map(|number| format!("# h{number}\n\nword{number}\n\n")).collect();
    let faulty = faulty(&[("long.md", &sections.concat())], Manner { ending_at: Some(0), ..Manner::default() })?;
    faulty.engine.call(&Call::Load(PATIENCE))?;
    let synced = sync(&faulty.engine, &[], Wait::Meaning)?;
    let report = synced.first().ok_or("a report")?;
    let asked = wide(faulty.served.asked().len());
    assert_eq!((report.numberless, asked.checked_sub(report.restarts)), (ONE_CALL_AND_ONE, Some(1)));
    Ok(())
}

#[test]
fn a_worker_that_hangs_up_is_replaced_and_a_search_it_leaves_says_so() -> Tested {
    let Faulty { _rig, engine, served: _served } =
        served(&NOTES, || Serving::cutting("tok", WorkerScript::new(Fake::new("m")), 2))?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    settled(&engine);
    let cut = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    let told = "meaning was left out, as the model did not answer: the words were searched; search again, and look at `sift status` if this stays";
    assert!(cut.partial.as_deref().is_some_and(|note| note.starts_with(told)), "{cut:?}");
    Ok(())
}

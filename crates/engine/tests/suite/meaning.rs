use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_engine::call::{Call, Syncing, Wait};
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, Reply, SyncPhase};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::worker::Serving;

use crate::rig::{
    Rig, Tested, abandoned, answered, listed, modelled, places, resting, searching, settled, status, sync,
};

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];

struct Meant {
    rig: Rig,
    front: ContentHash,
}

fn meant() -> Result<Meant, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let front = rig.model()?;
    Ok(Meant { rig, front })
}

fn working(meant: &Meant) -> Result<(Arc<Engine>, Serving), Box<dyn std::error::Error>> {
    let served = Serving::start(meant.front, "tok", "m")?;
    meant.rig.serve(&format!("tok@{}", served.address))?;
    Ok((Arc::new(meant.rig.engine()?), served))
}

fn fault_of(engine: &Engine) -> Result<String, Box<dyn std::error::Error>> {
    let synced = sync(engine, &[], Wait::Meaning)?;
    Ok(synced.first().and_then(|one| one.fault.clone()).ok_or("a fault")?)
}

#[test]
fn with_a_worker_a_sync_encodes_every_passage_and_a_search_answers_by_words_and_meaning() -> Tested {
    let kit = meant()?;
    let (engine, _served) = working(&kit)?;
    assert_eq!(status(&engine)?.model, ModelStatus::Unloaded);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(
        (one.phase, one.fault.as_deref(), one.added, one.passages, one.encoded),
        (SyncPhase::Done, None, 3, 3, 3)
    );
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned() });
    settled(&engine);
    assert_eq!(listed(&engine)?.first().map(|each| each.encoded), Some(3));
    let found = answered(&engine, &searching(&["amber cedar"], &[], 4_000))?;
    assert_eq!(places(&found).first().copied(), Some("notes/a.md:1-1"));
    assert_eq!(found.partial, None);
    let seen = status(&engine)?;
    assert!(seen.collections.first().is_some_and(|each| each.encoder.is_some() && !each.stages.is_empty()));
    abandoned(engine);
    Ok(())
}

#[test]
fn a_model_not_used_for_five_minutes_leaves_and_comes_back_with_the_next_search() -> Tested {
    let kit = meant()?;
    let (engine, _served) = working(&kit)?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    kit.rig.clock.advance(Duration::from_secs(299));
    engine.rest();
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned() });
    until(|| {
        kit.rig.clock.advance(Duration::from_secs(300));
        resting(&engine);
        status(&engine).is_ok_and(|seen| seen.model == ModelStatus::Unloaded)
    });
    engine.rest();
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_ne!(found.hits.len(), 0, "the words answer at once");
    assert_eq!(found.partial.as_deref(), Some("meaning was left out: the model is still loading"));
    modelled(&engine, |model| matches!(model, ModelStatus::Ready { .. }));
    assert_eq!(answered(&engine, &searching(&["amber"], &[], 4_000))?.partial, None);
    abandoned(engine);
    Ok(())
}

#[test]
fn a_model_used_within_the_last_five_minutes_stays_loaded_however_often_the_engine_rests() -> Tested {
    let kit = meant()?;
    let (engine, _served) = working(&kit)?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let rests = std::sync::atomic::AtomicUsize::new(0);
    until(|| {
        kit.rig.clock.advance(Duration::from_secs(1));
        engine.rest();
        rests.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= 200
    });
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned() });
    abandoned(engine);
    Ok(())
}

#[test]
fn a_worker_that_hangs_up_is_replaced_and_one_that_cannot_be_reached_is_tried_again_after_thirty_seconds() -> Tested {
    let kit = meant()?;
    let served = Serving::cutting(kit.front, "tok", Fake::new("m"), 1)?;
    let address = served.address.clone();
    kit.rig.serve(&format!("tok@{address}"))?;
    let engine = Arc::new(kit.rig.engine()?);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    settled(&engine);
    let cut = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert!(cut.partial.as_deref().is_some_and(|note| note.starts_with("meaning was left out: ")), "{cut:?}");
    until(|| {
        kit.rig.clock.advance(Duration::from_secs(300));
        engine.rest();
        status(&engine).is_ok_and(|seen| seen.model == ModelStatus::Unloaded)
    });
    drop(served);
    until(|| TcpStream::connect(&address).is_err());
    let loading = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(loading.partial.as_deref(), Some("meaning was left out: the model is still loading"));
    modelled(&engine, |model| matches!(model, ModelStatus::Failed(_)));
    let ModelStatus::Failed(failed) = status(&engine)?.model else { return Err("a failure".into()) };
    assert!(failed.starts_with("the model did not start: "), "{failed}");
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(found.partial, Some(format!("meaning was left out: {failed}")));
    assert_eq!(fault_of(&engine)?, format!("meaning: {failed}"));
    kit.rig.clock.advance(Duration::from_secs(29));
    assert_eq!(status(&engine)?.model, ModelStatus::Failed(failed));
    let hanging = TcpListener::bind(&address)?;
    kit.rig.clock.advance(Duration::from_secs(1));
    let retried = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(retried.partial.as_deref(), Some("meaning was left out: the model is still loading"));
    until(|| hanging.accept().is_ok());
    modelled(&engine, |model| *model != ModelStatus::Loading);
    drop(hanging);
    abandoned(engine);
    Ok(())
}

#[test]
fn a_worker_with_a_wrong_token_fails_the_meaning_leg_with_why() -> Tested {
    let kit = meant()?;
    let served = Serving::start(kit.front, "right", "m")?;
    kit.rig.serve(&format!("wrong@{}", served.address))?;
    assert!(fault_of(&kit.rig.engine()?)?.contains("the worker token is wrong"));
    Ok(())
}

#[test]
fn a_model_folder_that_is_missing_or_a_program_that_does_not_exist_fails_with_where_it_looked() -> Tested {
    let kit = meant()?;
    kit.rig.configure(|config| config.model = Some(kit.rig.dir.path().join("no-model")))?;
    let fault = fault_of(&kit.rig.engine()?)?;
    assert!(fault.starts_with("meaning: the model did not start: "), "{fault}");
    assert!(fault.contains("no-model"), "{fault}");
    kit.rig.serve("tok@127.0.0.1:1")?;
    kit.rig.configure(|config| config.worker = None)?;
    let again = fault_of(&kit.rig.engine()?)?;
    assert!(again.contains("a-worker-program-that-does-not-exist"), "{again}");
    Ok(())
}

#[test]
fn a_ranking_model_that_cannot_start_shows_as_failed_and_a_search_says_ranking_was_left_out() -> Tested {
    let kit = meant()?;
    let (engine, _served) = working(&kit)?;
    kit.rig.configure(|config| config.ranker = config.model.clone())?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(found.partial.as_deref(), Some("ranking was left out: the model is still loading"));
    until(|| status(&engine).is_ok_and(|seen| matches!(seen.ranker, ModelStatus::Failed(_))));
    let ModelStatus::Failed(failed) = status(&engine)?.ranker else { return Err("a failure".into()) };
    assert!(failed.contains("a-worker-program-that-does-not-exist"), "{failed}");
    abandoned(engine);
    Ok(())
}

#[test]
fn a_worker_that_cuts_the_line_mid_sync_is_ended_and_started_anew_by_the_next_sync() -> Tested {
    let kit = meant()?;
    let served = Serving::cutting(kit.front, "tok", Fake::new("m"), 0)?;
    kit.rig.serve(&format!("tok@{}", served.address))?;
    let engine = Arc::new(kit.rig.engine()?);
    let fault = fault_of(&engine)?;
    assert!(fault.starts_with("meaning: "), "{fault}");
    let again = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(again.first().map(|one| (one.fault.clone(), one.encoded)), Some((None, 3)));
    abandoned(engine);
    Ok(())
}

#[test]
fn a_silent_worker_shows_the_model_loading_and_a_sync_asked_meanwhile_runs_again_after_the_first() -> Tested {
    let kit = meant()?;
    let silent = TcpListener::bind("127.0.0.1:0")?;
    kit.rig.serve(&format!("tok@{}", silent.local_addr()?))?;
    let engine = kit.rig.engine()?;
    sync(&engine, &[], Wait::Nothing)?;
    modelled(&engine, |model| *model == ModelStatus::Loading);
    until(|| listed(&engine).is_ok_and(|all| all.iter().all(|each| each.syncing == Some(SyncPhase::Meaning))));
    let impatient =
        Call::Sync(Syncing { collections: Vec::new(), wait: Wait::Nothing, patience: Duration::from_millis(100) });
    let Reply::Synced(queued) = engine.call(&impatient)? else { return Err("a sync".into()) };
    assert_eq!(queued.first().map(|one| one.phase), Some(SyncPhase::Meaning));
    assert_eq!(engine.idle(), Duration::ZERO);
    drop(silent);
    settled(&engine);
    let seen = status(&engine)?;
    let last = seen.collections.first().and_then(|each| each.last.as_ref()).ok_or("a finished sync")?;
    assert!(last.fault.as_deref().is_some_and(|fault| fault.starts_with("meaning: ")), "{last:?}");
    Ok(())
}

#[test]
fn a_model_in_use_stays_loaded_past_the_idle_span_and_leaves_at_the_rest_after_its_work_is_done() -> Tested {
    let kit = meant()?;
    let paused = Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() });
    let served = Serving::with(kit.front, "tok", paused)?;
    kit.rig.serve(&format!("tok@{}", served.address))?;
    let engine = Arc::new(kit.rig.engine()?);
    sync(&engine, &[], Wait::Words)?;
    modelled(&engine, |model| matches!(model, ModelStatus::Ready { .. }));
    kit.rig.clock.advance(Duration::from_secs(301));
    engine.rest();
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned() });
    served.resume();
    settled(&engine);
    kit.rig.clock.advance(Duration::from_secs(299));
    engine.rest();
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned() });
    until(|| {
        kit.rig.clock.advance(Duration::from_secs(300));
        resting(&engine);
        status(&engine).is_ok_and(|seen| seen.model == ModelStatus::Unloaded)
    });
    abandoned(engine);
    Ok(())
}

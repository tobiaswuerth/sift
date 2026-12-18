use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::ContentHash;
use sift_core::time::{Clock, Deadline};
use sift_model::package::Package;
use sift_serve::call::Wait;
use sift_serve::engine::{Engine, Options};
use sift_serve::home::Home;
use sift_store::disk::{Disk, SystemClock};
use sift_testkit::clock::Still;
use sift_testkit::encoder::Fake;
use sift_testkit::tiny::{Kind, Pooled, write};
use sift_testkit::worker::Serving;

use crate::common::{Site, Tested, folders, listed, opened, options, places, search, status, sync};

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];

/// A home over `NOTES` whose model is a tiny package, reached through the worker address `worker`.
fn modelled(site: &Site, home: &Home, worker: &str) -> Result<ContentHash, Box<dyn std::error::Error>> {
    let notes = site.folder("alpha", &NOTES)?;
    let model = site.dir.path().join("model");
    write(&model, Kind::Qwen3, Pooled::Last)?;
    let clock: Arc<dyn Clock> = Arc::new(SystemClock::default());
    let package = Package::open(
        &Disk::new(Arc::clone(&clock)),
        &model,
        Deadline::within(clock.as_ref(), Duration::from_secs(30)),
    )?;
    let mut config = folders(&[("alpha", &notes)]);
    config.model = Some(model);
    config.worker = Some(worker.to_owned());
    home.write(&config)?;
    Ok(package.front)
}

fn fault_of(engine: &Engine) -> Result<String, Box<dyn std::error::Error>> {
    let synced = sync(engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(one.state, "failed", "{one:?}");
    Ok(one.fault.clone().unwrap_or_default())
}

#[test]
fn with_a_worker_a_sync_encodes_every_passage_and_a_search_answers_by_words_and_meaning() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let front = modelled(&site, &home, "tok@127.0.0.1:1")?;
    let served = Serving::start(front, "tok", "m")?;
    modelled(&site, &home, &format!("tok@{}", served.address))?;
    let engine = opened(&home)?;
    assert_eq!(status(&engine)?.model, "not started");
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.state.as_str(), one.fault.as_deref(), one.added), ("done", None, 3), "{one:?}");
    assert_eq!(one.encoded, one.passages);
    assert_eq!(status(&engine)?.model, "ready on cpu");
    let all = listed(&engine)?;
    assert_eq!(all.first().map(|each| each.encoded), Some(one.passages));
    let found = search(&engine, &["amber cedar"], &[], 4_000)?;
    assert_eq!(places(&found).first().map(String::as_str), Some("alpha/a.md:1-1"), "{found:?}");
    assert_eq!(found.partial, None);
    let detail = status(&engine)?;
    assert!(detail.collections.first().is_some_and(|each| each.encoder.is_some()));
    Ok(())
}

#[test]
fn a_sync_that_waits_for_words_reports_encoding_work_still_to_come_or_done() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let front = modelled(&site, &home, "tok@127.0.0.1:1")?;
    let served = Serving::start(front, "tok", "m")?;
    modelled(&site, &home, &format!("tok@{}", served.address))?;
    let engine = opened(&home)?;
    let synced = sync(&engine, &[], Wait::Words)?;
    assert!(["encoding", "done"].contains(&synced.first().map_or("", |one| one.state.as_str())), "{synced:?}");
    sift_testkit::clock::until(|| listed(&engine).is_ok_and(|all| all.iter().all(|one| one.syncing.is_none())));
    assert_eq!(listed(&engine)?.first().map(|one| one.encoded > 0), Some(true));
    Ok(())
}

#[test]
fn a_worker_address_without_a_token_a_wrong_token_or_another_model_fails_the_meaning_leg_with_why() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let front = modelled(&site, &home, "no-at-sign")?;
    let engine = opened(&home)?;
    assert!(fault_of(&engine)?.contains("write the worker as token@host:port"));
    drop(engine);
    let served = Serving::start(front, "right", "m")?;
    modelled(&site, &home, &format!("wrong@{}", served.address))?;
    let engine = opened(&home)?;
    assert!(fault_of(&engine)?.contains("the worker token is wrong"));
    drop(engine);
    let other = Serving::start(ContentHash::of(b"another"), "right", "m")?;
    modelled(&site, &home, &format!("right@{}", other.address))?;
    let engine = opened(&home)?;
    assert!(fault_of(&engine)?.contains("another model than this one"));
    Ok(())
}

#[test]
fn a_model_without_a_worker_address_starts_the_program_and_fails_with_where_it_looked() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    modelled(&site, &home, "tok@127.0.0.1:1")?;
    let mut config = home.read()?.0;
    config.worker = None;
    home.write(&config)?;
    let engine = opened(&home)?;
    let fault = fault_of(&engine)?;
    assert!(fault.contains("a-worker-program-that-does-not-exist"), "{fault}");
    Ok(())
}

#[test]
fn a_worker_that_does_not_answer_in_time_leaves_meaning_out_of_a_search_and_shows_as_loading() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let front = modelled(&site, &home, "tok@127.0.0.1:1")?;
    let served = Serving::start(front, "tok", "m")?;
    modelled(&site, &home, &format!("tok@{}", served.address))?;
    let first = opened(&home)?;
    sync(&first, &[], Wait::Meaning)?;
    drop(first);
    let silent = std::net::TcpListener::bind("127.0.0.1:0")?;
    modelled(&site, &home, &format!("tok@{}", silent.local_addr()?))?;
    let options = Options { patience: Duration::from_millis(200), ..options() };
    let engine = Engine::open(home.clone(), options)?;
    let found = search(&engine, &["amber"], &[], 4_000)?;
    assert_ne!(found.hits.len(), 0, "the words leg answers");
    assert_eq!(found.partial.as_deref(), Some("meaning was left out: the model is still loading"));
    assert_eq!(status(&engine)?.model, "loading");
    Ok(())
}

#[test]
fn vectors_of_a_model_the_config_no_longer_names_leave_meaning_out_of_a_search() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let front = modelled(&site, &home, "tok@127.0.0.1:1")?;
    let served = Serving::start(front, "tok", "m")?;
    modelled(&site, &home, &format!("tok@{}", served.address))?;
    let first = opened(&home)?;
    sync(&first, &[], Wait::Meaning)?;
    drop(first);
    let mut config = home.read()?.0;
    (config.model, config.worker) = (None, None);
    home.write(&config)?;
    let engine = opened(&home)?;
    let found = search(&engine, &["amber"], &[], 4_000)?;
    assert_ne!(found.hits.len(), 0, "the words leg answers");
    let note = found.partial.unwrap_or_default();
    assert!(note.starts_with("meaning was left out: "), "{note}");
    Ok(())
}

#[test]
fn a_worker_whose_encoding_fails_leaves_the_sync_failed_with_the_reason_of_the_meaning_leg() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let front = modelled(&site, &home, "tok@127.0.0.1:1")?;
    let served = Serving::with(front, "tok", Fake::new("m").failing_from(0))?;
    modelled(&site, &home, &format!("tok@{}", served.address))?;
    let engine = opened(&home)?;
    let fault = fault_of(&engine)?;
    assert!(fault.starts_with("meaning: ") && fault.contains("told to fail"), "{fault}");
    Ok(())
}

#[test]
fn a_remote_worker_whose_link_broke_is_started_anew_at_the_next_call() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let front = modelled(&site, &home, "tok@127.0.0.1:1")?;
    let served = Serving::cutting(front, "tok", Fake::new("m"), 0)?;
    modelled(&site, &home, &format!("tok@{}", served.address))?;
    let engine = opened(&home)?;
    let fault = fault_of(&engine)?;
    assert!(fault.contains("ended without an answer"), "{fault}");
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.state.as_str(), one.fault.as_deref()), ("done", None), "{one:?}");
    assert_eq!(status(&engine)?.model, "ready on cpu");
    let all = listed(&engine)?;
    let collection = all.first().ok_or("one collection")?;
    assert_eq!((collection.encoded, collection.passages), (3, 3));
    let found = search(&engine, &["amber cedar"], &[], 4_000)?;
    assert_eq!(places(&found).first().map(String::as_str), Some("alpha/a.md:1-1"), "{found:?}");
    assert_eq!(found.partial, None);
    Ok(())
}

#[test]
fn a_worker_that_could_not_be_started_is_tried_again_after_a_while() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let front = modelled(&site, &home, &format!("tok@{}", listener.local_addr()?))?;
    let still = Arc::new(Still::default());
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&still);
    let timed = Home::new(&home.folder, Arc::new(Disk::new(Arc::clone(&clock))), clock);
    let engine = Arc::new(Engine::open(timed, options())?);
    // The machine of the worker hangs up at the first start, as one that is still starting would.
    let refusing = std::thread::spawn(move || listener.accept().map(|(stream, _)| drop(stream)).map(|()| listener));
    let fault = fault_of(&engine)?;
    assert!(fault.contains("the model did not start"), "{fault}");
    let listener = refusing.join().map_err(|_| "the refusing thread panicked")??;
    let _served = Serving::on(listener, front, "tok", Fake::new("m"))?;
    assert!(fault_of(&engine)?.contains("the model did not start"), "a failed start is not tried again at once");
    still.advance(Duration::from_secs(31));
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.state.as_str(), one.fault.as_deref()), ("done", None), "{one:?}");
    assert_eq!(listed(&engine)?.first().map(|one| (one.encoded, one.passages)), Some((3, 3)));
    Ok(())
}

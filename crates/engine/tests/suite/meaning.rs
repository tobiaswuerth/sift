use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use sift_core::hash::{ContentHash, checksum};
use sift_core::num::{far, wide};
use sift_core::wire::Writer;
use sift_engine::call::Wait;
use sift_engine::config::{ModelChoice, WorkerAt};
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, SyncPhase};
use sift_testkit::clock::until;
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::VPN;
use sift_testkit::vouched::{hang_up_on, received};
use sift_testkit::worker::Serving;
use sift_tls::duplex::TlsLink;

use crate::rig::{
    Rig, Tested, Unplugged, abandoned, answered, listed, modelled, places, resting, runtime_folder, searching, settled,
    status, sync, timing_options, worker_program,
};

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];
const WRONG_TOKEN: &str = "the worker token is wrong";
const FAILED_KIND: u8 = 7;

fn refusal_frame(reason: &str) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.byte(FAILED_KIND);
    writer.number(0);
    writer.text(reason);
    let body = writer.finish();
    let mut frame = Vec::new();
    frame.extend_from_slice(&wide(body.len()).to_le_bytes());
    frame.extend_from_slice(&checksum(&body).to_le_bytes());
    frame.extend_from_slice(&body);
    frame
}

fn drained(stream: &mut TlsLink) -> std::io::Result<()> {
    let mut head = [0_u8; 8];
    stream.read_exact(&mut head)?;
    let mut check = [0_u8; 8];
    stream.read_exact(&mut check)?;
    let mut body = vec![0_u8; far(u64::from_le_bytes(head))];
    stream.read_exact(&mut body)
}

fn refusal_stream(mut stream: TlsLink, frame: &[u8]) -> std::io::Result<()> {
    drained(&mut stream)?;
    stream.write_all(frame)?;
    stream.flush()
}

fn refusing_worker(reason: &str) -> Result<String, Box<dyn std::error::Error>> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let frame = refusal_frame(reason);
    drop(std::thread::spawn(move || -> std::io::Result<()> {
        let (stream, _) = listener.accept()?;
        refusal_stream(received(stream)?, &frame)
    }));
    Ok(address)
}

pub(crate) struct Meant {
    pub(crate) rig: Rig,
    front: ContentHash,
}

pub(crate) fn meant() -> Result<Meant, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    let front = rig.model()?;
    Ok(Meant { rig, front })
}

pub(crate) fn working(meant: &Meant) -> Result<(Arc<Engine>, Serving), Box<dyn std::error::Error>> {
    let served = Serving::start(meant.front, "tok", "m")?;
    meant.rig.serve(&format!("tok@{}", served.address))?;
    Ok((Arc::new(meant.rig.engine()?), served))
}

pub(crate) fn fault_of(engine: &Engine) -> Result<String, Box<dyn std::error::Error>> {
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
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    settled(&engine);
    assert_eq!(listed(&engine)?.first().map(|each| each.encoded), Some(3));
    let found = answered(&engine, &searching(&["amber cedar"], &[], 4_000))?;
    assert_eq!(places(&found).first().copied(), Some("notes/a.md:1-1"));
    assert_eq!(found.partial, None);
    let seen = status(&engine)?;
    let detail = seen.collections.first().ok_or("one collection")?;
    assert_eq!(detail.encoder.as_deref().map(str::len), Some(64));
    let stages: Vec<&str> = detail.stages.iter().map(|stage| stage.name).collect();
    assert_eq!(stages, ["list", "diff", "read", "convert", "index", "merge", "passages", "tokenize", "encode"]);
    abandoned(engine);
    Ok(())
}

#[test]
fn an_engine_with_a_worker_needs_of_the_package_the_recipe_and_the_tokenizer_alone() -> Tested {
    let kit = meant()?;
    let folder = kit.rig.home.read()?.model.package().cloned().ok_or("the package")?;
    for part in ["graphs.gpu", "graphs.cpu"] {
        std::fs::remove_dir_all(folder.join(part))?;
    }
    std::fs::remove_file(folder.join("reference.bin"))?;
    let (engine, _served) = working(&kit)?;
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!((one.phase, one.fault.as_deref(), one.passages, one.encoded), (SyncPhase::Done, None, 3, 3));
    settled(&engine);
    let found = answered(&engine, &searching(&["amber cedar"], &[], 4_000))?;
    assert_eq!((places(&found).first().copied(), found.partial.as_deref()), (Some("notes/a.md:1-1"), None));
    abandoned(engine);
    Ok(())
}

#[test]
fn a_sync_with_the_real_worker_program_encodes_every_passage() -> Tested {
    let kit = meant()?;
    let runtime = runtime_folder()?;
    kit.rig.configure(|config| {
        config.runtime = Some(runtime);
        config.route = Some(sift_model::libraries::ModelRoute::Cpu);
    })?;
    let mut chosen = crate::rig::options();
    chosen.program = worker_program()?;
    let engine = Arc::new(Engine::open(kit.rig.home, chosen, Arc::new(Unplugged))?);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    let one = synced.first().ok_or("one sync")?;
    assert_eq!(
        (one.phase, one.fault.as_deref(), one.added, one.passages, one.encoded),
        (SyncPhase::Done, None, 3, 3, 3)
    );
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    let found = answered(&engine, &searching(&["amber cedar"], &[], 4_000))?;
    assert_eq!(places(&found).first().copied(), Some("notes/a.md:1-1"));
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
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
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
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    abandoned(engine);
    Ok(())
}

#[test]
fn a_worker_that_cannot_be_reached_is_tried_again_after_thirty_seconds() -> Tested {
    let kit = meant()?;
    let (engine, served) = working(&kit)?;
    let address = served.address.clone();
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    until(|| {
        kit.rig.clock.advance(Duration::from_secs(300));
        engine.rest();
        status(&engine).is_ok_and(|seen| seen.model == ModelStatus::Unloaded)
    });
    drop(served);
    until(|| TcpListener::bind(&address).map(|gone| hang_up_on(gone, 1)).is_ok());
    let loading = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(loading.partial.as_deref(), Some("meaning was left out: the model is still loading"));
    modelled(&engine, |model| matches!(model, ModelStatus::Failed(_)));
    let ModelStatus::Failed(failed) = status(&engine)?.model else { return Err("a failure".into()) };
    assert!(failed.starts_with("the model did not start: "), "{failed}");
    let found = answered(&engine, &searching(&["amber"], &[], 4_000))?;
    assert_eq!(found.partial, Some(format!("meaning was left out: {failed}")));
    assert!(failed.ends_with("; sift tries again in 30 s, or at once with `sift sync`"), "{failed}");
    kit.rig.clock.advance(Duration::from_secs(29));
    assert_eq!(status(&engine)?.model, ModelStatus::Failed(failed.replace("in 30 s", "in 1 s")));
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
fn a_failed_model_is_kept_when_another_setting_changes_and_rebuilt_when_its_worker_does() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    rig.configure(|config| config.model = ModelChoice::Package(rig.dir.path().join("no-model")))?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    let ModelStatus::Failed(reason) = status(&engine)?.model else { return Err("a failure".into()) };
    rig.configure(|config| config.listen = Some("127.0.0.1:7000".to_owned()))?;
    assert_eq!(status(&engine)?.model, ModelStatus::Failed(reason));
    let elsewhere = WorkerAt::parse("tok@127.0.0.1:1")?;
    rig.configure(|config| config.worker = Some(elsewhere))?;
    assert_eq!(status(&engine)?.model, ModelStatus::Unloaded);
    Ok(())
}

#[test]
fn a_sync_reports_the_time_it_took_and_is_not_idle_while_a_worker_is_still_waiting() -> Tested {
    let kit = meant()?;
    let silent = TcpListener::bind("127.0.0.1:0")?;
    kit.rig.serve(&format!("tok@{}", silent.local_addr()?))?;
    let chosen = timing_options(&kit.rig, Duration::from_secs(5));
    let engine = Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?;
    let queued = sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(queued.first().map(|one| one.elapsed_ms), Some(5_000));
    assert_eq!(engine.idle(), Duration::ZERO);
    hang_up_on(silent, usize::MAX);
    settled(&engine);
    let seen = status(&engine)?;
    let last = seen.collections.first().and_then(|each| each.last.as_ref()).ok_or("a finished sync")?;
    assert_eq!((last.elapsed_ms, last.phase), (5_000, SyncPhase::Done));
    assert_eq!(listed(&engine)?.len(), 1);
    kit.rig.clock.advance(Duration::from_secs(2));
    assert_eq!(engine.idle(), Duration::from_secs(2));
    Ok(())
}

#[test]
fn a_worker_with_a_wrong_token_fails_the_meaning_leg_with_why() -> Tested {
    let kit = meant()?;
    let address = refusing_worker(WRONG_TOKEN)?;
    kit.rig.serve(&format!("wrong@{address}"))?;
    let engine = kit.rig.engine()?;
    let fault = fault_of(&engine)?;
    assert!(fault.contains(WRONG_TOKEN), "{fault}");
    let shown = status(&engine)?.model;
    assert!(matches!(&shown, ModelStatus::Failed(why) if why.contains(WRONG_TOKEN)), "{shown:?}");
    Ok(())
}

#[test]
fn a_model_folder_that_is_missing_or_a_program_that_does_not_exist_fails_with_where_it_looked() -> Tested {
    let kit = meant()?;
    kit.rig.configure(|config| config.model = ModelChoice::Package(kit.rig.dir.path().join("no-model")))?;
    let first = kit.rig.engine()?;
    let fault = fault_of(&first)?;
    assert!(fault.starts_with("meaning: the model did not start: "), "{fault}");
    assert!(fault.contains("no-model"), "{fault}");
    settled(&first);
    drop(first);
    kit.rig.serve("tok@127.0.0.1:1")?;
    kit.rig.configure(|config| (config.worker, config.worker_certificate) = (None, None))?;
    let again = fault_of(&kit.rig.engine()?)?;
    assert!(again.contains("a-worker-program-that-does-not-exist"), "{again}");
    Ok(())
}

#[test]
fn a_worker_that_cuts_the_line_mid_sync_is_started_anew_and_the_same_sync_encodes_every_passage() -> Tested {
    let kit = meant()?;
    let served = Serving::cutting(kit.front, "tok", Fake::new("m"), 0)?;
    kit.rig.serve(&format!("tok@{}", served.address))?;
    let engine = Arc::new(kit.rig.engine()?);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded, one.restarts)), Some((None, 3, 1)));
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
    let queued = sync(&engine, &[], Wait::Words)?;
    assert_eq!(queued.first().map(|one| (one.phase, one.unchanged, one.added)), Some((SyncPhase::Meaning, 3, 0)));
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
    until(|| !served.asked().is_empty());
    kit.rig.clock.advance(Duration::from_secs(301));
    engine.rest();
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    served.resume();
    settled(&engine);
    kit.rig.clock.advance(Duration::from_secs(299));
    engine.rest();
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "cpu".to_owned(), note: None });
    until(|| {
        kit.rig.clock.advance(Duration::from_secs(300));
        resting(&engine);
        status(&engine).is_ok_and(|seen| seen.model == ModelStatus::Unloaded)
    });
    abandoned(engine);
    Ok(())
}

#[test]
fn encoded_counts_the_passages_that_are_alive_once_a_file_was_changed() -> Tested {
    let kit = meant()?;
    let names: Vec<String> = (0..40).map(|number| format!("note-{number}.md")).collect();
    let texts: Vec<String> = (0..40).map(|number| format!("pebble quartz ridge number{number}")).collect();
    let files: Vec<(&str, &str)> = names.iter().map(String::as_str).zip(texts.iter().map(String::as_str)).collect();
    kit.rig.folder("notes", &files)?;
    let (engine, _served) = working(&kit)?;
    sync(&engine, &[], Wait::Meaning)?;
    kit.rig.folder("notes", &[("a.md", "amber cedar delta ember, rewritten")])?;
    let again = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(again.first().map(|one| (one.changed, one.fault.clone())), Some((1, None)));
    settled(&engine);
    let seen = status(&engine)?;
    let counted: Vec<[u64; 3]> =
        seen.collections.iter().map(|each| [each.dead, each.described.passages, each.described.encoded]).collect();
    assert_eq!(counted, [[1, 43, 43]]);
    Ok(())
}

#[test]
fn a_collection_set_to_keep_more_dimensions_than_the_model_gives_is_told_so_by_its_sync() -> Tested {
    let kit = meant()?;
    kit.rig.configure(|config| {
        config.dimensions.insert("notes".to_owned(), 4_096);
    })?;
    let (engine, _served) = working(&kit)?;
    let store = kit.rig.home.store("notes");
    let told = "the collection is set to keep 4096 dimensions of each vector, and the model gives 128: set between 1 \
                and 128";
    assert_eq!(fault_of(&engine)?, format!("meaning: {}: {told}", store.display()));
    abandoned(engine);
    Ok(())
}

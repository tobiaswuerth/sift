use std::net::TcpListener;
use std::sync::Arc;
use std::time::Duration;

use sift_engine::call::Wait;
use sift_engine::config::{AgentNamed, ModelChoice};
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, SyncPhase};
use sift_testkit::encoder::{Fake, Manner};
use sift_testkit::kit::VPN;
use sift_testkit::scripted::WorkerScript;
use sift_testkit::vouched::hang_up_on;
use sift_testkit::worker::Serving;

use crate::rig::{
    Rig, Tested, Unplugged, abandoned, answered, host, listed, places, searching, served_by, settled, status, sync,
    timing_options,
};

const NOTES: [(&str, &str); 3] = [
    ("a.md", "amber cedar delta ember"),
    ("b.md", "fjord garnet harbor island"),
    ("c.md", "juniper kelp lantern meadow"),
];
const WRONG_TOKEN: &str = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";

pub(crate) struct Meant {
    pub(crate) rig: Rig,
}

pub(crate) fn meant() -> Result<Meant, Box<dyn std::error::Error>> {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &NOTES)?;
    rig.add("notes", &folder)?;
    rig.model()?;
    Ok(Meant { rig })
}

pub(crate) fn working(meant: &Meant) -> Result<(Arc<Engine>, Serving), Box<dyn std::error::Error>> {
    let served = Serving::start("tok", Fake::new("m"))?;
    host(&meant.rig, &served);
    let engine = meant.rig.engine()?;
    Ok((Arc::new(engine), served))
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
    let note = Some("nothing waits for it".to_owned());
    assert_eq!(status(&engine)?.model, ModelStatus::Ready { device: "the processor".to_owned(), note });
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
    let elsewhere = TcpListener::bind("127.0.0.1:0")?;
    let agent = AgentNamed::parse(&format!("tok@{}", elsewhere.local_addr()?))?;
    hang_up_on(elsewhere, usize::MAX);
    rig.configure(|config| config.agent = Some(agent))?;
    assert!(matches!(status(&engine)?.model, ModelStatus::Failed(why) if why.contains("no-model")));
    Ok(())
}

#[test]
fn a_sync_reports_the_time_it_took_and_is_not_idle_while_its_agent_is_still_at_work() -> Tested {
    let kit = meant()?;
    let paused = Fake::with("m", Manner { pausing_at: Some(0), ..Manner::default() });
    let served = Serving::with("tok", WorkerScript::new(paused))?;
    host(&kit.rig, &served);
    let chosen = timing_options(&kit.rig, Duration::from_secs(5));
    let engine = Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?;
    let queued = sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(queued.first().map(|one| one.elapsed_ms), Some(5_000));
    assert_eq!(engine.idle(), Duration::ZERO);
    served.resume();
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
fn an_agent_that_is_given_a_wrong_token_is_shown_with_why() -> Tested {
    let kit = meant()?;
    let served = Serving::start("tok", Fake::new("m"))?;
    kit.rig.serve(&format!("wrong@{}", served.address))?;
    let engine = kit.rig.engine()?;
    let shown = status(&engine)?.agents.pop().ok_or("the agent the settings name")?;
    let told = (shown.agent, shown.refused, shown.fault);
    assert_eq!(told, (served.address.clone(), true, Some(WRONG_TOKEN.to_owned())));
    Ok(())
}

#[test]
fn a_model_folder_that_is_missing_fails_with_where_it_looked() -> Tested {
    let kit = meant()?;
    kit.rig.configure(|config| config.model = ModelChoice::Package(kit.rig.dir.path().join("no-model")))?;
    let first = kit.rig.engine()?;
    let fault = fault_of(&first)?;
    assert!(fault.starts_with("meaning: "), "{fault}");
    assert!(fault.contains("no-model"), "{fault}");
    Ok(())
}

#[test]
fn a_worker_that_cuts_the_line_mid_sync_is_started_anew_and_the_same_sync_encodes_every_passage() -> Tested {
    let kit = meant()?;
    let served = Serving::cutting("tok", WorkerScript::new(Fake::new("m")), 0)?;
    served_by(&kit.rig, &served)?;
    let engine = Arc::new(kit.rig.engine()?);
    let synced = sync(&engine, &[], Wait::Meaning)?;
    assert_eq!(synced.first().map(|one| (one.fault.clone(), one.encoded, one.restarts)), Some((None, 3, 1)));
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

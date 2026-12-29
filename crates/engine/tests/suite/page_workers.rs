use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::Wait;
use sift_engine::config::{AgentNamed, Config};
use sift_engine::engine::{Engine, Options};
use sift_engine::reply::{ModelStatus, PagesReading, PagesWaiting};
use sift_proto::worker::ModelKind;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::Fake;
use sift_testkit::reader::{PageLot, page_name, whole};
use sift_testkit::reading_models::describer_stub;
use sift_testkit::scripted::WorkerScript;
use sift_testkit::vouched::papers_in;
use sift_testkit::worker::Serving;

use crate::page_places::found;
use crate::relay::Relay;
use crate::rig::{NO_OWN_AGENT, Tested, follow, status, unhost};
use crate::scans::{Scans, detail, only, readers_loaded, text_of, waits};
use crate::toldagent::{ToldAgent, unable_for};
use crate::twin::OWN_WHY;

const TOKEN: &str = "tok";
const WRONG_TOKEN: &str = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";
const OUTLINE_AND_CROP: usize = 2;

struct Elsewhere {
    scans: Scans,
    served: Serving,
}

fn at(address: &str) -> Result<AgentNamed, Box<dyn Error>> {
    Ok(AgentNamed::parse(&format!("{TOKEN}@{address}"))?)
}

fn elsewhere(files: &[&str]) -> Result<Elsewhere, Box<dyn Error>> {
    let scans = Scans::new()?;
    scans.collection("scans", files)?;
    scans.reader()?;
    let reader = Some(Arc::clone(&scans.fake));
    let served = Serving::with(TOKEN, WorkerScript { encoder: Arc::new(Fake::new("m")), ranker: None, reader })?;
    let (agent, certificate) = (at(&served.address)?, papers_in(scans.rig.dir.path())?.certificate);
    scans.rig.configure(|config| (config.agent, config.agent_certificate) = (Some(agent), Some(certificate)))?;
    follow(&scans.rig, &served);
    Ok(Elsewhere { scans, served })
}

fn without_own(scans: &Scans) -> Result<Engine, Box<dyn Error>> {
    unhost(&scans.rig);
    let chosen = scans.options()?;
    scans.engine_with(chosen)
}

#[test]
fn a_scan_is_read_by_the_reading_model_of_another_machine_and_none_is_started_here() -> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp", "b.bmp"])?;
    let engine = without_own(&scans)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.fault, synced.pages), (None, PagesWaiting::default()));
    let note = Some("work waits for it".to_owned());
    let ready = ModelStatus::Ready { device: format!("the processor at {}", served.address), note };
    assert_eq!(status(&engine)?.reader, ready);
    assert_eq!(readers_loaded(&scans), 0);
    assert_eq!(found(&engine, "text")?.len(), 2);
    drop(served);
    Ok(())
}

fn left(engine: &Engine) -> Result<String, Box<dyn Error>> {
    only(engine, "scans", Wait::Pages)?;
    let pages = detail(engine, "scans")?.pages;
    assert_eq!((pages.waiting.pages, pages.refused), (1, 0));
    let PagesReading::Ended(why) = pages.waiting.reading else { return Err("a reason".into()) };
    Ok(why)
}

#[test]
fn pages_wait_with_the_reason_while_the_agent_elsewhere_refuses_them_and_are_read_once_it_does_not() -> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
    let good = scans.rig.home.read()?;
    let engine = without_own(&scans)?;
    let stranger = AgentNamed::parse(&format!("other@{}", served.address))?;
    let cases: [(Config, &str); 2] = [
        (Config { agent_certificate: None, ..good.clone() }, "is not vouched for by a trusted one (UnknownIssuer)"),
        (Config { agent: Some(stranger), ..good.clone() }, WRONG_TOKEN),
    ];
    for (config, reason) in cases {
        scans.rig.configure(|held| *held = config)?;
        let ended = left(&engine)?;
        let shown = status(&engine)?.agents.pop().ok_or("the agent the settings name")?;
        let why = shown.fault.ok_or("a fault of that agent")?;
        assert!(why.contains(reason), "{why}");
        assert_eq!(ended, format!("this machine: {NO_OWN_AGENT}; {}: {why}", shown.agent));
    }
    scans.rig.configure(|held| *held = good)?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, PagesWaiting::default());
    assert_eq!(readers_loaded(&scans), 0);
    Ok(())
}

#[test]
fn pages_wait_for_an_agent_elsewhere_that_does_not_answer_with_no_page_refused_and_are_read_once_it_does() -> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
    let relay = Relay::to(&served.address)?;
    relay.cut();
    let agent = Some(at(&relay.address)?);
    scans.rig.configure(|config| config.agent = agent)?;
    unhost(&scans.rig);
    let pulse: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
    let engine = scans.engine_with(Options { pulse, ..scans.options()? })?;
    status(&engine)?;
    let note = only(&engine, "scans", Wait::Words)?.note.ok_or("what the pages wait for")?;
    let named = format!("the agent at {} does not answer and is tried again 10 s after each try: ", relay.address);
    assert!(note.starts_with(&named), "{note}");
    waits(&engine, "scans", |pages| matches!(pages.reading, PagesReading::Underway { .. }));
    let seen = status(&engine)?;
    assert!(matches!(&seen.reader, ModelStatus::Unanswered(why) if why.starts_with(&named)), "{:?}", seen.reader);
    let pages = detail(&engine, "scans")?.pages;
    assert_eq!((pages.waiting.pages, pages.refused, scans.fake.asked(0)), (1, 0, Vec::new()));
    relay.mend();
    scans.rig.clock.advance(Duration::from_secs(10));
    waits(&engine, "scans", |left| left.pages == 0);
    assert_eq!(detail(&engine, "scans")?.pages.refused, 0);
    drop(served);
    Ok(())
}

#[test]
fn a_page_whose_worker_elsewhere_ended_is_read_again_by_the_one_that_answers_next() -> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
    scans.lot("a.bmp", PageLot::EndsOnce(whole(&text_of("a.bmp"))))?;
    let engine = without_own(&scans)?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, PagesWaiting::default());
    let page = page_name("a.bmp", 1);
    assert_eq!((scans.fake.asked(2), detail(&engine, "scans")?.pages.refused), (vec![page.clone(), page], 0));
    drop(served);
    Ok(())
}

#[test]
fn a_page_whose_agent_elsewhere_is_lost_again_and_again_is_counted_from_the_first_loss_and_said_from_the_second()
-> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
    scans.lot("a.bmp", PageLot::Held(whole(&text_of("a.bmp"))))?;
    let relay = Relay::to(&served.address)?;
    let agent = Some(at(&relay.address)?);
    scans.rig.configure(|config| config.agent = agent)?;
    unhost(&scans.rig);
    let pulse: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
    let engine = scans.engine_with(Options { pulse, ..scans.options()? })?;
    only(&engine, "scans", Wait::Words)?;
    let said = [None, Some(format!("the agent at {} was lost 2 times while it held the same page", relay.address))];
    for (losses, note) in (1..).zip(&said) {
        until(|| served.asked().len() == losses * OUTLINE_AND_CROP);
        let turned_away = relay.turned_away();
        relay.cut();
        until(|| relay.turned_away() > turned_away);
        status(&engine)?;
        relay.mend();
        scans.rig.clock.advance(Duration::from_secs(10));
        until(|| served.asked().len() == (losses + 1) * OUTLINE_AND_CROP);
        until(|| detail(&engine, "scans").is_ok_and(|seen| seen.described.note == *note));
        let last = detail(&engine, "scans")?.last.ok_or("the last sync")?;
        assert_eq!(last.restarts, u64::try_from(losses)?);
    }
    scans.fake.let_go("a.bmp", 1);
    waits(&engine, "scans", |left| left.pages == 0);
    let seen = detail(&engine, "scans")?;
    assert_eq!((seen.pages.read, seen.pages.refused, seen.described.note), (1, 0, None));
    assert_eq!(only(&engine, "scans", Wait::Pages)?.restarts, 0);
    drop(served);
    Ok(())
}

#[test]
fn pages_that_wait_for_any_model_of_the_reading_say_which_agent_elsewhere_they_wait_for() -> Tested {
    for kind in [ModelKind::Layout, ModelKind::Describing] {
        let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
        let folder = scans.rig.home.read()?.reader.package().cloned().ok_or("a reading model")?;
        describer_stub(&Disk::from(Arc::<Still>::clone(&scans.rig.clock)), &folder, "one")?;
        let relay = Relay::to(&served.address)?;
        relay.cut();
        let agent = Some(at(&relay.address)?);
        scans.rig.configure(|config| config.agent = agent)?;
        let own = ToldAgent::default();
        unable_for(&own, kind, OWN_WHY);
        let pulse: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
        let engine = scans.engine_with(Options { agent: own.own(), pulse, ..scans.options()? })?;
        status(&engine)?;
        let note = only(&engine, "scans", Wait::Words)?.note.ok_or("what the pages wait for")?;
        let begins = format!("the agent at {} does not answer and is tried again 10 s after each try: ", relay.address);
        assert!(note.starts_with(&begins) && note.ends_with(&format!("this machine: {OWN_WHY}")), "{kind:?}: {note}");
        drop(served);
    }
    Ok(())
}

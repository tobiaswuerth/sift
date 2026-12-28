use std::error::Error;
use std::net::TcpListener;
use std::sync::Arc;

use sift_engine::call::Wait;
use sift_engine::config::{AgentNamed, Config};
use sift_engine::engine::Engine;
use sift_engine::reply::{ModelStatus, PagesReading, PagesWaiting};
use sift_testkit::encoder::Fake;
use sift_testkit::reader::{PageLot, page_name, whole};
use sift_testkit::scripted::WorkerScript;
use sift_testkit::vouched::{hang_up_on, papers_in};
use sift_testkit::worker::Serving;

use crate::page_places::found;
use crate::rig::{NO_OWN_AGENT, Tested, follow, status, unhost};
use crate::scans::{Scans, detail, only, readers_loaded, text_of};

const TOKEN: &str = "tok";
const WRONG_TOKEN: &str = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";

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
fn pages_wait_with_the_reason_while_the_agent_elsewhere_does_not_serve_them_and_are_read_once_it_does() -> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
    let good = scans.rig.home.read()?;
    let engine = without_own(&scans)?;
    let absent = TcpListener::bind("127.0.0.1:0")?;
    let nobody = at(&absent.local_addr()?.to_string())?;
    hang_up_on(absent, 8);
    let stranger = AgentNamed::parse(&format!("other@{}", served.address))?;
    let cases: [(Config, &str); 3] = [
        (Config { agent_certificate: None, ..good.clone() }, "is not vouched for by a trusted one (UnknownIssuer)"),
        (Config { agent: Some(stranger), ..good.clone() }, WRONG_TOKEN),
        (Config { agent: Some(nobody), ..good.clone() }, "was not greeted over TLS"),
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

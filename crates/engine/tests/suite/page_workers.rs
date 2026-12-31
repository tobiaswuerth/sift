use std::error::Error;
use std::io::{ErrorKind, Read};
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::access::Granted;
use sift_engine::config::{AgentNamed, Config, ModelChoice};
use sift_engine::engine::{Engine, Options};
use sift_engine::page_reply::{PagesReading, PagesTold};
use sift_engine::reply::{ModelStatus, SyncPhase, Synced};
use sift_proto::worker::ModelKind;
use sift_store::disk::Disk;
use sift_testkit::clock::{Still, until};
use sift_testkit::encoder::Fake;
use sift_testkit::reader::{PageLot, page_name, whole};
use sift_testkit::reading_models::describer_stub;
use sift_testkit::scripted::WorkerScript;
use sift_testkit::vouched::papers_in;
use sift_testkit::worker::{Serving, serving_all_but};

use crate::asking::taking_up;
use crate::page_places::found;
use crate::relay::Relay;
use crate::rig::{NO_OWN_AGENT, Tested, Wait, follow, listed, status, sync, unhost};
use crate::scans::{Scans, detail, only, readers_loaded, scans_on, text_of, waits, whole_pages};
use crate::toldagent::{ToldAgent, unable_for};
use crate::twin::OWN_WHY;

const TOKEN: &str = "tok";
const WRONG_TOKEN: &str = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";
const LAYOUT: usize = 1;
const UNTOLD: &str = "this did not work where the collection is served: whoever runs that sift can see why";

pub(crate) struct Elsewhere {
    pub(crate) scans: Scans,
    pub(crate) served: Serving,
}

pub(crate) fn at(address: &str) -> Result<AgentNamed, Box<dyn Error>> {
    Ok(AgentNamed::parse(&format!("{TOKEN}@{address}"))?)
}

pub(crate) fn elsewhere(files: &[&str]) -> Result<Elsewhere, Box<dyn Error>> {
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
    assert_eq!((synced.fault, synced.pages), (None, whole_pages(2)));
    let note = Some("nothing waits for it".to_owned());
    let ready = ModelStatus::Ready { device: format!("the processor at {}", served.address), note };
    assert_eq!(status(&engine)?.reader, ready);
    assert_eq!(readers_loaded(&scans), 0);
    assert_eq!(found(&engine, "text")?.len(), 2);
    drop(served);
    Ok(())
}

#[test]
fn a_scan_is_read_on_another_machine_where_this_one_holds_the_recipes_of_the_reading_model_alone() -> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
    let whole = scans.rig.home.read()?.reader.package().cloned().ok_or("a reading model")?;
    let bare = scans.rig.dir.path().join("recipes");
    for part in std::fs::read_dir(&whole)? {
        let part = part?;
        let place = bare.join(part.file_name());
        std::fs::create_dir_all(&place)?;
        std::fs::copy(part.path().join("package.json"), place.join("package.json"))?;
    }
    scans.rig.configure(|config| config.reader = ModelChoice::Package(bare))?;
    let engine = without_own(&scans)?;
    let synced = only(&engine, "scans", Wait::Pages)?;
    assert_eq!((synced.fault, synced.pages), (None, whole_pages(1)));
    drop(served);
    Ok(())
}

fn left(engine: &Engine) -> Result<String, Box<dyn Error>> {
    only(engine, "scans", Wait::Pages)?;
    let pages = detail(engine, "scans")?.pages;
    assert_eq!((pages.told.held.pages_left, pages.refused), (1, 0));
    let PagesReading::Ended(why) = pages.told.reading else { return Err("a reason".into()) };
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
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, whole_pages(1));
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
    waits(&engine, "scans", |pages| matches!(&pages.reading, PagesReading::Waiting(why) if why.starts_with(&named)));
    let seen = status(&engine)?;
    assert!(matches!(&seen.reader, ModelStatus::Unanswered(why) if why.starts_with(&named)), "{:?}", seen.reader);
    let pages = detail(&engine, "scans")?.pages;
    assert_eq!((pages.told.held.pages_left, pages.refused, scans.fake.asked(0)), (1, 0, Vec::new()));
    relay.mend();
    scans.rig.clock.advance(Duration::from_secs(10));
    waits(&engine, "scans", |told| *told == whole_pages(1));
    assert_eq!(detail(&engine, "scans")?.pages.refused, 0);
    drop(served);
    Ok(())
}

#[test]
fn a_page_whose_worker_elsewhere_ended_is_read_again_by_the_one_that_answers_next() -> Tested {
    let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
    scans.lot("a.bmp", PageLot::EndsOnce(whole(&text_of("a.bmp"))))?;
    let engine = without_own(&scans)?;
    assert_eq!(only(&engine, "scans", Wait::Pages)?.pages, whole_pages(1));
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
    let engine = Arc::new(scans.engine_with(Options { pulse, ..scans.options()? })?);
    let asking = Arc::clone(&engine);
    let waiting =
        std::thread::spawn(move || only(&asking, "scans", Wait::Pages).map_err(|failure| failure.to_string()));
    let said = [None, Some(format!("the agent at {} was lost 2 times while it held the same page", relay.address))];
    for (losses, note) in (1..).zip(&said) {
        until(|| served.asked().len() == LAYOUT + losses);
        let turned_away = relay.turned_away();
        relay.cut();
        until(|| relay.turned_away() > turned_away);
        status(&engine)?;
        relay.mend();
        scans.rig.clock.advance(Duration::from_secs(10));
        until(|| served.asked().len() == LAYOUT + losses + 1);
        until(|| detail(&engine, "scans").is_ok_and(|seen| seen.described.note == *note));
    }
    let meanwhile = sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(meanwhile.into_iter().map(|one| one.note).collect::<Vec<_>>(), [said[1].clone()]);
    scans.answer_all(&["a.bmp"])?;
    let read = waiting.join().map_err(|_broke| "the caller broke off")??;
    let entered = PagesTold { taken_up: true, ..whole_pages(1) };
    assert_eq!((read.pages, read.fault, read.note, read.restarts), (entered, None, None, 2));
    let seen = detail(&engine, "scans")?;
    assert_eq!((seen.pages.read, seen.pages.refused, seen.described.note), (1, 0, None));
    assert_eq!(only(&engine, "scans", Wait::Pages)?.restarts, 0);
    drop(served);
    Ok(())
}

fn waited_for(kind: ModelKind, told: &Synced) -> Result<String, Box<dyn Error>> {
    match (kind, &told.pages.reading) {
        (ModelKind::Layout, PagesReading::Waiting(why))
        | (ModelKind::Describing, PagesReading::Underway { pictures_wait: Some(why), .. }) => Ok(why.clone()),
        (_, other) => Err(format!("{kind:?}: {other:?}").into()),
    }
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
        let told = only(&engine, "scans", Wait::Words)?;
        let note = waited_for(kind, &told)?;
        assert_eq!(told.note.as_ref(), (kind == ModelKind::Layout).then_some(&note), "{kind:?}");
        let begins = format!("the agent at {} does not answer and is tried again 10 s after each try: ", relay.address);
        assert!(note.starts_with(&begins) && note.ends_with(&format!("this machine: {OWN_WHY}")), "{kind:?}: {note}");
        let reach = Granted::Scoped { collections: ["scans".to_owned()].into(), sync: true };
        let afar = taking_up(&engine, "scans", reach)?;
        let shown = format!("{afar:?}");
        assert!(!shown.contains(&relay.address) && !shown.contains(OWN_WHY), "{kind:?}: {shown}");
        assert_eq!(waited_for(kind, &afar)?, UNTOLD, "{kind:?}");
        drop(served);
    }
    Ok(())
}

fn still_awaits_a_greeting(caller: &mut TcpStream) -> bool {
    loop {
        match caller.read(&mut [0; 1 << 10]) {
            Ok(0) => return false,
            Ok(_) => {}
            Err(error) => return error.kind() == ErrorKind::WouldBlock,
        }
    }
}

const NO_ENCODER: &str = "this machine cannot run the encoder";

#[test]
fn pages_are_read_here_for_every_collection_while_a_sync_waits_for_the_agent_elsewhere_that_encodes() -> Tested {
    let unable = |script| serving_all_but(ModelKind::Embedding, NO_ENCODER, TOKEN, script);
    let scans = scans_on(Fake::new("m"), unable)?;
    for (name, file) in [("scans", "a.bmp"), ("others", "b.bmp")] {
        std::fs::write(scans.collection(name, &[file])?.join("note.md"), "amber cedar delta")?;
    }
    scans.reader()?;
    let speechless = TcpListener::bind("127.0.0.1:0")?;
    scans.rig.serve(&format!("{TOKEN}@{}", speechless.local_addr()?))?;
    let engine = scans.engine()?;
    let words = sync(&engine, &[], Wait::Words)?;
    assert_eq!(words.iter().map(|one| (one.fault.clone(), one.encoded)).collect::<Vec<_>>(), [(None, 0), (None, 0)]);
    let (mut caller, _) = speechless.accept()?;
    caller.set_nonblocking(true)?;
    assert!(still_awaits_a_greeting(&mut caller), "the words were told before that agent was given up");
    let mut asked = scans.fake.asked(2);
    asked.sort();
    assert_eq!(asked, [page_name("a.bmp", 1), page_name("b.bmp", 1)]);
    let syncing: Vec<_> = listed(&engine)?.into_iter().map(|each| each.syncing).collect();
    assert_eq!(syncing, [Some(SyncPhase::Meaning); 2], "both still wait for the encoder");
    drop((caller, speechless));
    Ok(())
}

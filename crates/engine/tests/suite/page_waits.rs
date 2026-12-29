use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Engine, Options};
use sift_engine::page_reply::PagesReading;
use sift_engine::reply::{LeftUndone, Reply, SyncPhase};
use sift_testkit::clock::{Still, until};
use sift_testkit::worker::Serving;

use crate::page_workers::{Elsewhere, at, elsewhere};
use crate::relay::Relay;
use crate::rig::{NO_OWN_AGENT, Tested, status, unhost};
use crate::scans::{Scans, detail, held_scans, only, read_out, text_of, waits, whole_pages};

const TRY: Duration = Duration::from_secs(10);
const PAGES_CUT: &str = "pages were still being read: `sift sync` goes on with them";
const TAKEN_OUT: &str = "the settings name no other agent any more: sync again to read on this machine";

struct Afar {
    engine: Arc<Engine>,
    relay: Relay,
    scans: Scans,
    served: Serving,
}

impl Afar {
    fn new(prepared: impl Fn(&Scans) -> Tested) -> Result<Self, Box<dyn Error>> {
        let Elsewhere { scans, served } = elsewhere(&["a.bmp"])?;
        prepared(&scans)?;
        let relay = Relay::to(&served.address)?;
        let agent = Some(at(&relay.address)?);
        scans.rig.configure(|config| config.agent = agent)?;
        unhost(&scans.rig);
        let engine = Arc::new(opened(&scans)?);
        Ok(Self { engine, relay, scans, served })
    }

    fn cut(&self) -> Tested {
        let turned_away = self.relay.turned_away();
        self.relay.cut();
        until(|| status(&self.engine).is_ok() && self.relay.turned_away() > turned_away);
        status(&self.engine).map(drop)
    }

    fn silence(&self) -> String {
        format!("the agent at {} does not answer and is tried again 10 s after each try: ", self.relay.address)
    }
}

fn opened(scans: &Scans) -> Result<Engine, Box<dyn Error>> {
    let pulse: Arc<dyn Clock> = Arc::<Still>::clone(&scans.rig.clock);
    scans.engine_with(Options { pulse, ..scans.options()? })
}

#[test]
fn a_stop_while_pages_wait_for_the_agent_elsewhere_ends_the_wait_at_once_and_keeps_what_was_read() -> Tested {
    let afar = Afar::new(|scans| scans.hold("a.bmp"))?;
    let asking = Arc::clone(&afar.engine);
    let waiting = std::thread::spawn(move || only(&asking, "scans", Wait::Pages).map_err(|error| error.to_string()));
    let layout_and_crop = 2;
    until(|| afar.served.asked().len() == layout_and_crop);
    afar.cut()?;
    afar.relay.mend();
    afar.scans.rig.clock.advance(TRY);
    until(|| afar.served.asked().len() == layout_and_crop + 1);
    afar.cut()?;
    let twice = format!("the agent at {} was lost 2 times while it held the same page", afar.relay.address);
    until(|| detail(&afar.engine, "scans").is_ok_and(|seen| seen.described.note.as_ref() == Some(&twice)));
    let silence = afar.silence();
    waits(
        &afar.engine,
        "scans",
        |pages| matches!(&pages.reading, PagesReading::Waiting(why) if why.contains(&silence)),
    );
    assert_eq!(afar.engine.call(&Call::Stop)?, Reply::Stopping { note: Some(PAGES_CUT.to_owned()) });
    let cut_off = waiting.join().map_err(|_broke| "the caller broke off")??;
    let stopped = cut_off.fault.as_deref() == Some(crate::rig::STOPPED_SYNC);
    assert_eq!((stopped, cut_off.restarts), (true, 2), "each lost link that held the page is counted");
    assert_eq!(afar.engine.close(), Ok(LeftUndone::Pages));
    let Afar { engine, relay, scans, served } = afar;
    drop(engine);
    read_out(&scans);
    relay.mend();
    scans.answer_all(&["a.bmp"])?;
    let again = opened(&scans)?;
    let left = detail(&again, "scans")?.pages;
    assert_eq!((left.told.held.pages_left, left.refused), (1, 0));
    assert_eq!(only(&again, "scans", Wait::Pages)?.pages, whole_pages(1));
    assert_eq!(scans.fake.asked(0), ["a.bmp page 1"], "its layout is not asked for again");
    drop(served);
    Ok(())
}

#[test]
fn passages_and_pages_that_wait_for_the_same_agent_elsewhere_are_told_of_in_one_sentence() -> Tested {
    let afar = Afar::new(|scans| {
        scans.rig.model()?;
        Ok(std::fs::write(scans.rig.folder("scans", &[])?.join("note.md"), text_of("note.md"))?)
    })?;
    afar.cut()?;
    let told = only(&afar.engine, "scans", Wait::Words)?;
    let note = told.note.ok_or("what the sync waits for")?;
    assert_eq!(told.phase, SyncPhase::Meaning);
    assert!(note.starts_with(&afar.silence()) && note.ends_with(&format!("this machine: {NO_OWN_AGENT}")), "{note}");
    assert_eq!(note.matches("does not answer").count(), 1, "{note}");
    assert!(matches!(told.pages.reading, PagesReading::Waiting(why) if why == note));
    afar.relay.mend();
    afar.scans.rig.clock.advance(TRY);
    waits(&afar.engine, "scans", |pages| *pages == whole_pages(1));
    Ok(())
}

#[test]
fn pages_whose_agent_elsewhere_is_taken_out_of_the_settings_are_called_back_with_that_reason() -> Tested {
    let afar = Afar::new(|_| Ok(()))?;
    afar.cut()?;
    only(&afar.engine, "scans", Wait::Words)?;
    afar.scans.rig.configure(|config| (config.agent, config.agent_certificate) = (None, None))?;
    status(&afar.engine)?;
    waits(&afar.engine, "scans", |pages| !matches!(pages.reading, PagesReading::Waiting(_)));
    let pages = detail(&afar.engine, "scans")?.pages;
    assert_eq!(pages.told, held_scans(1, PagesReading::Recalled(TAKEN_OUT.to_owned())));
    Ok(())
}

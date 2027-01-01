use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use sift_engine::call::Call;
use sift_engine::engine::{Engine, Options};
use sift_engine::reply::{ModelStatus, Reply, SyncPhase, Synced};

use crate::meaning::{Meant, meant};
use crate::rig::{Tested, Unplugged, Wait, answered, options, places, searching, settled, status, sync};
use crate::toldagent::{ToldAgent, put_off};
use crate::twin::{OWN_WHY, package_of, unable_own};

const TRY: Duration = Duration::from_secs(10);
const REASONS: [&str; 3] = [
    "the agent serves as many engines as it can: end one of them first",
    "the link to the engine could not be made ready: no such option",
    "the caller did not greet as an engine in time: try again",
];

type Waiting = JoinHandle<Result<Vec<Synced>, String>>;

struct Fullness {
    engine: Arc<Engine>,
    kit: Meant,
    far: ToldAgent,
    address: String,
    own: ToldAgent,
}

fn opened(kit: &Meant, own: &ToldAgent) -> Result<Arc<Engine>, Box<dyn std::error::Error>> {
    let chosen = Options { agent: own.own(), ..options(&kit.rig) };
    Ok(Arc::new(Engine::open(kit.rig.home.clone(), chosen, Arc::new(Unplugged))?))
}

fn beside(reason: Option<&str>) -> Result<Fullness, Box<dyn std::error::Error>> {
    let kit = meant()?;
    let package = package_of(&kit.rig)?;
    let (own, far) = (unable_own(package), ToldAgent::default());
    far.fetching(package);
    far.files_are_here();
    put_off(&far, reason);
    let address = far.listening()?;
    kit.rig.serve(&format!("tok@{address}"))?;
    let engine = opened(&kit, &own)?;
    Ok(Fullness { engine, kit, far, address, own })
}

impl Fullness {
    fn waiting(&self) -> Result<Waiting, Box<dyn std::error::Error>> {
        let told = sync(&self.engine, &[], Wait::Words)?.pop().ok_or("one collection")?;
        assert_eq!((told.phase, told.fault), (SyncPhase::Meaning, None));
        let asking = Arc::clone(&self.engine);
        Ok(std::thread::spawn(move || sync(&asking, &[], Wait::Pages).map_err(|error| error.to_string())))
    }

    fn sentence(&self, reason: &str) -> String {
        let address = &self.address;
        format!(
            "the agent at {address} cannot take this engine just now and is tried again 10 s after each try: {reason}; \
             this machine: {OWN_WHY}"
        )
    }
}

fn heard(waiting: Waiting) -> Result<Synced, Box<dyn std::error::Error>> {
    let told = waiting.join().map_err(|_broke| "the caller broke off")??;
    Ok(told.into_iter().next().ok_or("one collection")?)
}

#[test]
fn a_sync_waits_for_an_agent_that_cannot_take_the_engine_just_now_and_goes_on_once_it_can() -> Tested {
    for reason in REASONS {
        let full = beside(Some(reason))?;
        let first = full.waiting()?;
        let seen = status(&full.engine);
        put_off(&full.far, None);
        full.kit.rig.clock.advance(TRY);
        let (told, seen) = (heard(first)?, seen?);
        assert_eq!(seen.model, ModelStatus::Unanswered(full.sentence(reason)));
        let named = seen.agents.into_iter().find(|agent| agent.agent == full.address).ok_or("the named agent")?;
        assert_eq!((named.put_off, named.refused), (true, false));
        assert_eq!(named.fault.as_deref(), Some(reason));
        assert_eq!((told.phase, told.fault, told.encoded), (SyncPhase::Done, None, 3));
    }
    Ok(())
}

#[test]
fn a_search_says_which_agent_cannot_take_the_engine_just_now_and_why() -> Tested {
    for reason in REASONS {
        let Fullness { engine, kit, far, address, own } = beside(None)?;
        assert_eq!(sync(&engine, &[], Wait::Meaning)?.pop().and_then(|one| one.fault), None);
        settled(&engine);
        drop(engine);
        put_off(&far, Some(reason));
        let full = Fullness { engine: opened(&kit, &own)?, kit, far, address, own };
        let found = answered(&full.engine, &searching(&["amber"], &[], 4_000))?;
        assert_eq!(places(&found), ["notes/a.md:1-1"]);
        assert_eq!(found.partial, Some(format!("meaning was left out: {}", full.sentence(reason))));
    }
    Ok(())
}

#[test]
fn a_stop_ends_the_wait_for_an_agent_that_cannot_take_the_engine_just_now() -> Tested {
    for reason in REASONS {
        let full = beside(Some(reason))?;
        let first = full.waiting()?;
        let (seen, stopping) = (status(&full.engine), full.engine.call(&Call::Stop));
        let told = heard(first)?;
        assert_eq!(seen?.model, ModelStatus::Unanswered(full.sentence(reason)));
        let note = "a sync of `notes` was still running: `sift sync` finishes it";
        assert_eq!(stopping?, Reply::Stopping { note: Some(note.to_owned()) });
        let stopped = "the engine stopped while a sync was running: run `sift sync` again to finish it";
        assert_eq!(told.fault.as_deref(), Some(stopped));
        settled(&full.engine);
    }
    Ok(())
}

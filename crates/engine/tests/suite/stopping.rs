use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use sift_engine::access::Granted;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Engine, call_with};
use sift_engine::fault::Fault;
use sift_engine::reply::{Reply, Synced};
use sift_sched::pool::Task;
use sift_testkit::kit::VPN;

use crate::rig::{Rig, Tested, Unplugged, options, sync, syncing};

const STOPPED: &str = "the engine stopped while a sync was running: run `sift sync` again to finish it";

#[test]
fn a_stop_call_is_answered_and_asks_the_engine_to_halt() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    assert!(!engine.halt().asked(Duration::ZERO));
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping);
    assert!(engine.halt().asked(Duration::ZERO));
    Ok(())
}

#[test]
fn a_wait_to_see_whether_a_halt_was_asked_answers_once_the_stop_comes() -> Tested {
    let rig = Rig::new()?;
    let engine = Arc::new(rig.engine()?);
    let waiting = Arc::clone(&engine);
    let (ready_tx, ready_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let waiter = std::thread::spawn(move || {
        if ready_tx.send(()).is_err() {
            return Err("the test stopped listening");
        }
        let asked = waiting.halt().asked(Duration::from_secs(30));
        done_tx.send(asked).map_err(|_error| "the test stopped listening")
    });
    ready_rx.recv()?;
    engine.call(&Call::Stop)?;
    assert!(done_rx.recv()?);
    waiter.join().map_err(|_error| "the helper thread panicked")??;
    Ok(())
}

#[test]
fn a_stop_during_a_sync_says_what_happened_and_what_to_do() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let mut chosen = options();
    chosen.starter = Arc::new(|name: String, work: Task| {
        drop(name);
        drop(work);
        Ok(())
    });
    let engine = Engine::open(rig.home, chosen, Arc::new(Unplugged))?;
    sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping);
    assert_eq!(engine.close(), Err(Fault::Failed(STOPPED.to_owned())));
    Ok(())
}

fn stalled(rig: &Rig) -> Result<Engine, Box<dyn std::error::Error>> {
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let mut chosen = options();
    chosen.starter = Arc::new(|name: String, work: Task| {
        drop(name);
        drop(work);
        Ok(())
    });
    Ok(Engine::open(rig.home.clone(), chosen, Arc::new(Unplugged))?)
}

#[test]
fn a_stop_while_a_caller_waits_for_its_sync_tells_the_caller_that_the_engine_stopped() -> Tested {
    let rig = Rig::new()?;
    let engine = Arc::new(stalled(&rig)?);
    let waiting = Arc::clone(&engine);
    let waiter = std::thread::spawn(move || {
        let named = Granted::Scoped { collections: ["notes".to_owned()].into(), sync: true };
        [Granted::Everything, named].map(|reach| call_with(&waiting, &syncing(&["notes"], Wait::Words), &reach))
    });
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping);
    for told in waiter.join().map_err(|_error| "the waiting caller panicked")? {
        let Reply::Synced(told) = told? else { return Err("a sync is answered with its report".into()) };
        let names: Vec<&str> = told.iter().map(|synced| synced.name.as_str()).collect();
        let faults: Vec<Option<&str>> = told.iter().map(|synced| synced.fault.as_deref()).collect();
        assert_eq!(names, ["notes"]);
        assert_eq!((faults, told.iter().all(Synced::stopped)), (vec![Some(STOPPED)], true));
    }
    Ok(())
}

#[test]
fn a_sync_asked_for_after_the_stop_is_told_as_stopped_also_to_who_waits_for_nothing() -> Tested {
    let rig = Rig::new()?;
    let engine = stalled(&rig)?;
    let begun = sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(begun.first().map(|synced| (synced.fault.as_deref(), synced.stopped())), Some((None, false)));
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping);
    let told = sync(&engine, &[], Wait::Nothing)?;
    let told: Vec<_> = told.iter().map(|one| (one.name.as_str(), one.fault.as_deref(), one.stopped())).collect();
    assert_eq!(told, [("notes", Some(STOPPED), true)]);
    Ok(())
}

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use sift_core::time::Clock;
use sift_engine::access::Granted;
use sift_engine::call::{Call, Wait};
use sift_engine::engine::{Engine, Options, call_with};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::{LeftUndone, Reply, Synced};
use sift_sched::pool::{Naps, Task};
use sift_testkit::clock::{Still, until};
use sift_testkit::kit::VPN;
use sift_testkit::memory::{Memory, stalled_write};

use crate::rig::{Gate, Rig, Tested, Unplugged, gated, options, settled, sync, syncing};

const SOON_GIVEN_UP: Duration = Duration::from_millis(20);
const STOPPED: &str = "the engine stopped while a sync was running: run `sift sync` again to finish it";
const CUT_OFF: &str = "a sync of `notes` was still running: `sift sync` finishes it";

#[test]
fn a_stop_call_is_answered_and_asks_the_engine_to_halt() -> Tested {
    let rig = Rig::new()?;
    let engine = rig.engine()?;
    assert!(!engine.halt().asked(Duration::ZERO));
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: None });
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

fn hasty(rig: &Rig) -> Options {
    Options { naps: Naps { patience: SOON_GIVEN_UP, ..Naps::default() }, ..options(rig) }
}

fn in_memory(rig: &mut Rig) -> Arc<Memory> {
    let clock: Arc<dyn Clock> = Arc::<Still>::clone(&rig.clock);
    let files = Arc::new(Memory::from(Arc::clone(&clock)));
    rig.home = Home::new(&rig.home.folder, Arc::<Memory>::clone(&files), clock);
    files
}

fn stalled(rig: &Rig) -> Result<Engine, Box<dyn std::error::Error>> {
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let mut chosen = options(rig);
    chosen.starter = Arc::new(|name: String, work: Task| {
        drop(name);
        drop(work);
        Ok(())
    });
    Ok(Engine::open(rig.home.clone(), chosen, Arc::new(Unplugged))?)
}

fn cut_off() -> LeftUndone {
    LeftUndone::Sync { collections: vec!["notes".to_owned()] }
}

#[test]
fn an_engine_closed_during_a_sync_says_that_the_sync_was_left_undone() -> Tested {
    let rig = Rig::new()?;
    let engine = stalled(&rig)?;
    sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(CUT_OFF.to_owned()) });
    assert_eq!(engine.close(), Ok(cut_off()));
    Ok(())
}

#[test]
fn a_fault_of_the_shutdown_is_told_before_the_sync_it_cut_off() -> Tested {
    let mut rig = Rig::new()?;
    let files = in_memory(&mut rig);
    let engine = stalled(&rig)?;
    sync(&engine, &[], Wait::Nothing)?;
    files.faults.refuse_at(files.faults.changes());
    let told = engine.close().err().ok_or("the notes could not be written")?;
    assert!(told.to_string().contains("DOUBTED"), "{told}");
    assert_eq!(engine.close(), Ok(cut_off()));
    Ok(())
}

#[test]
fn an_engine_closed_while_a_step_of_a_sync_holds_on_says_that_the_sync_was_left_undone() -> Tested {
    let mut rig = Rig::new()?;
    let files = in_memory(&mut rig);
    rig.add("notes", &rig.folder("notes", &[("vpn.md", VPN)])?)?;
    let engine = Engine::open(rig.home.clone(), hasty(&rig), Arc::new(Unplugged))?;
    let step = stalled_write(&files.faults, ".lex");
    sync(&engine, &[], Wait::Nothing)?;
    until(|| step.met());
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(CUT_OFF.to_owned()) });
    let closed = engine.close();
    step.end();
    assert_eq!(closed, Ok(cut_off()));
    settled(&engine);
    Ok(())
}

#[test]
fn a_thread_that_does_not_end_without_a_sync_is_a_fault_told_after_that_of_the_notes() -> Tested {
    let mut rig = Rig::new()?;
    let files = in_memory(&mut rig);
    rig.add("notes", &rig.folder("notes", &[("vpn.md", VPN)])?)?;
    let (gate, mut chosen) = (Gate::closed(), Options { threads: 1, ..hasty(&rig) });
    chosen.starter = gated("sift-pool-0", Arc::clone(&gate));
    let engine = Engine::open(rig.home.clone(), chosen, Arc::new(Unplugged))?;
    files.faults.refuse_at(files.faults.changes());
    let told = engine.close().err().ok_or("the notes could not be written")?;
    assert!(told.to_string().contains("DOUBTED"), "{told}");
    let stuck = "the worker threads did not end in time: sift-pool-0";
    assert_eq!(engine.close(), Err(Fault::Failed(stuck.to_owned())));
    gate.open();
    Ok(())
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
    assert!(matches!(engine.call(&Call::Stop)?, Reply::Stopping { .. }));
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
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(CUT_OFF.to_owned()) });
    let told = sync(&engine, &[], Wait::Nothing)?;
    let told: Vec<_> = told.iter().map(|one| (one.name.as_str(), one.fault.as_deref(), one.stopped())).collect();
    assert_eq!(told, [("notes", Some(STOPPED), true)]);
    Ok(())
}

#[test]
fn a_stop_names_three_of_the_collections_whose_syncs_it_cuts_off_and_counts_the_others() -> Tested {
    let rig = Rig::new()?;
    let engine = stalled(&rig)?;
    let told = |named: &str| format!("a sync of {named} was still running: `sift sync` finishes it");
    let mut cut = vec!["notes".to_owned()];
    for (name, named) in [
        ("amber", "`amber` and `notes`"),
        ("birch", "`amber`, `birch` and `notes`"),
        ("cedar", "`amber`, `birch`, `cedar` and 1 more"),
        ("delta", "`amber`, `birch`, `cedar` and 2 more"),
    ] {
        cut.push(name.to_owned());
        cut.sort();
        assert_eq!(LeftUndone::Sync { collections: cut.clone() }.told("sift"), Some(told(named)));
        rig.add(name, &rig.folder(name, &[("vpn.md", VPN)])?)?;
    }
    let both = LeftUndone::SyncAndPages { collections: vec!["amber".to_owned(), "notes".to_owned()] };
    let said = "a sync of `amber` and `notes` was still running and pages were still to be read: `sift sync` goes on with both";
    assert_eq!(both.told("sift").as_deref(), Some(said));
    sync(&engine, &[], Wait::Nothing)?;
    let named = Some(told("`amber`, `birch`, `cedar` and 2 more"));
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: named.clone() });
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: named });
    assert_eq!(engine.close(), Ok(LeftUndone::Sync { collections: cut }));
    Ok(())
}

#[test]
fn a_stop_after_a_sync_that_ended_names_nothing() -> Tested {
    let rig = Rig::new()?;
    rig.add("notes", &rig.folder("notes", &[("vpn.md", VPN)])?)?;
    let engine = rig.engine()?;
    sync(&engine, &[], Wait::Meaning)?;
    settled(&engine);
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: None });
    assert_eq!(engine.close(), Ok(LeftUndone::Nothing));
    Ok(())
}

#[test]
fn a_sync_asked_for_behind_another_that_a_stop_keeps_from_beginning_is_told_as_cut_off() -> Tested {
    let rig = Rig::new()?;
    let folder = rig.folder("notes", &[("vpn.md", VPN)])?;
    rig.add("notes", &folder)?;
    let gate = Gate::closed();
    let chosen = Options { starter: gated("sift-sync", Arc::clone(&gate)), ..options(&rig) };
    let engine = Engine::open(rig.home, chosen, Arc::new(Unplugged))?;
    sync(&engine, &[], Wait::Nothing)?;
    sync(&engine, &[], Wait::Nothing)?;
    assert_eq!(engine.call(&Call::Stop)?, Reply::Stopping { note: Some(CUT_OFF.to_owned()) });
    gate.open();
    settled(&engine);
    assert_eq!(engine.close(), Ok(cut_off()));
    Ok(())
}

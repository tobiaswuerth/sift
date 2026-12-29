use std::sync::Arc;
use std::sync::mpsc::channel;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use sift_engine::call::{Call, Reading, View};
use sift_engine::door::{DOOR, found, vacated};
use sift_engine::fault::Fault;
use sift_engine::reply::Reply;
use sift_serve::host::{DoorWaits, Doors, Given, Host};
use sift_testkit::latch::Latch;

use crate::accept::{PATIENCE, Stuck};
use crate::rig::{Engines, Tested, caller};

const CUT_OFF: &str = "the engine was stopped before it answered this call: make the call again if you still need it";

type Asked = JoinHandle<Result<Reply, Fault>>;

fn asked(stuck: &Stuck, engines: &Arc<Engines>) -> Result<Asked, &'static str> {
    let calling = caller(&stuck.rig.home, engines);
    let pointers = vec!["far/a.md".to_owned()];
    let call = Call::Read(Reading { pointers, size: 100, shape: View::Lines, fields: Vec::new() });
    let asked = thread::spawn(move || calling.call(&call));
    if stuck.entered.closed_after(PATIENCE) { Err("the handler was not reached") } else { Ok(asked) }
}

#[test]
fn a_stop_takes_the_door_back_before_it_is_answered_though_another_call_is_still_open() -> Tested {
    let stuck = Stuck::begin()?;
    let engines = Engines::new();
    let host = Host::open(&stuck.engine)?;
    let open = asked(&stuck, &engines)?;
    assert_eq!(caller(&stuck.rig.home, &engines).reach(&Call::Stop)?, Some(Reply::Stopping { note: None }));
    assert_eq!((found(&stuck.rig.home), stuck.rig.home.get(DOOR)?), (None, None));
    stuck.released.release();
    let Reply::Documents(read) = open.join().map_err(|_panicked| "the caller panicked")?? else {
        return Err("no documents".into());
    };
    assert_eq!(read.failed.first().map(|missed| missed.reason.as_str()), Some("the handler was released"));
    host.close()?;
    drop(stuck.engine);
    drop(vacated(&stuck.rig.home)?);
    assert_eq!(engines.started(), 0);
    Ok(())
}

#[test]
fn a_call_still_open_when_the_doors_have_waited_is_told_of_the_stop_and_starts_no_other_engine() -> Tested {
    let stuck = Stuck::begin()?;
    let engines = Engines::new();
    let waits = DoorWaits { drain: Duration::from_millis(50), ..DoorWaits::default() };
    let mut host = Host::open_given(&stuck.engine, Given { waits, ..Given::loopback()? })?;
    let open = asked(&stuck, &engines)?;
    assert_eq!(caller(&stuck.rig.home, &engines).reach(&Call::Stop)?, Some(Reply::Stopping { note: None }));
    let mut seen = Vec::new();
    host.serve_until(&mut |doors| {
        seen.push(doors);
        stuck.engine.halt().asked(Duration::ZERO)
    })?;
    let closing = thread::spawn(move || host.close());
    let told = open.join().map_err(|_panicked| "the caller panicked")?;
    stuck.released.release();
    closing.join().map_err(|_panicked| "the close panicked")??;
    assert_eq!((told, engines.started()), (Err(Fault::Failed(CUT_OFF.to_owned())), 0));
    assert_eq!(seen, [Doors::Open, Doors::Paused]);
    Ok(())
}

#[test]
fn doors_that_pause_ask_whether_to_close_only_once_the_open_call_is_answered() -> Tested {
    let stuck = Stuck::begin()?;
    let mut host = Host::open(&stuck.engine)?;
    let open = asked(&stuck, &Engines::new())?;
    let mut answered = Vec::new();
    host.serve_until(&mut |doors| {
        answered.push((doors, !stuck.released.closed_after(Duration::ZERO)));
        if doors == Doors::Open {
            let released = Arc::clone(&stuck.released);
            thread::spawn(move || {
                Latch::default().closed_after(Duration::from_millis(100));
                released.release();
            });
        }
        true
    })?;
    assert_eq!(answered, [(Doors::Open, false), (Doors::Paused, true)]);
    open.join().map_err(|_panicked| "the caller panicked")??;
    host.close()?;
    Ok(())
}

#[test]
fn a_door_waits_as_long_as_the_page_says_unless_told_otherwise() {
    let DoorWaits { pause, greeting, asking, taking, drain, linger } = DoorWaits::default();
    assert_eq!(pause, Duration::from_millis(100));
    assert_eq!([greeting, asking, taking, drain, linger], [5, 5, 20, 5, 1].map(Duration::from_secs));
}

#[test]
fn a_door_closes_though_the_work_of_a_call_never_ends() -> Tested {
    let stuck = Stuck::begin()?;
    let engines = Engines::new();
    let (drain, linger) = (Duration::from_millis(50), Duration::from_millis(300));
    let waits = DoorWaits { drain, linger, ..DoorWaits::default() };
    let host = Host::open_given(&stuck.engine, Given { waits, ..Given::loopback()? })?;
    let open = asked(&stuck, &engines)?;
    let (telling, ended) = channel();
    let closing = thread::spawn(move || telling.send(host.close()));
    let closed = ended.recv_timeout(PATIENCE);
    stuck.released.release();
    closing.join().map_err(|_panicked| "the close panicked")??;
    assert_eq!(closed, Ok(Ok(())));
    let told = open.join().map_err(|_panicked| "the caller panicked")?;
    assert_eq!(told, Err(Fault::Failed(CUT_OFF.to_owned())));
    Ok(())
}

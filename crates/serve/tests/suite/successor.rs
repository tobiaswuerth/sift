use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_engine::call::Call;
use sift_engine::door::DOOR;
use sift_engine::engine::Engine;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_serve::client::Caller;
use sift_serve::host::Host;
use sift_testkit::clock::Still;
use sift_testkit::wire::Canned;

use crate::rig::{Engines, Rig, Tested, caller};

const REACH: Duration = Duration::from_secs(20);

type Event = Box<dyn FnOnce() + Send>;

struct Eventful {
    still: Still,
    event: Mutex<Option<Event>>,
}

impl Clock for Eventful {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
        let event = locked(&self.event).take();
        if let Some(event) = event {
            event();
        }
    }
}

fn waited_through(home: &Home, event: impl FnOnce() + Send + 'static) -> Home {
    let event: Option<Event> = Some(Box::new(event));
    Home { clock: Arc::new(Eventful { still: Still::default(), event: Mutex::new(event) }), ..home.clone() }
}

struct Succeeded {
    rig: Rig,
    engine: Arc<Engine>,
    _left: Canned,
}

impl Succeeded {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let rig = Rig::seeded()?;
        let engine = rig.engine()?;
        let left = Canned::start(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}".to_vec(), Duration::ZERO)?;
        rig.home.put(DOOR, format!("{{\"address\":\"{}\",\"token\":\"t\"}}", left.address).as_bytes())?;
        Ok(Self { rig, engine, _left: left })
    }

    fn announcing(&self, opened: &Arc<Mutex<Option<Result<Host, Fault>>>>) -> Caller {
        let (engine, opened) = (Arc::clone(&self.engine), Arc::clone(opened));
        let home = waited_through(&self.rig.home, move || *locked(&opened) = Some(Host::open(&engine)));
        Caller::new(home, Arc::new(|_: &Home| Err(Fault::Failed("a second engine was started".to_owned()))))
    }
}

const fn counted(reply: &Reply) -> usize {
    if let Reply::Collections(listed) = reply { listed.len() } else { 0 }
}

#[test]
fn while_an_engine_whose_door_does_not_answer_holds_the_home_no_other_is_started_and_the_caller_told() -> Tested {
    let Succeeded { rig, engine, _left } = Succeeded::new()?;
    let engines = Engines::new();
    let calling = caller(&rig.home, &engines);
    let said = format!(
        "an engine holds {}, but its door does not answer as this sift's does: it may be an older sift that still \
         runs: end its process",
        rig.home.folder.display()
    );
    let begun = rig.home.clock.now();
    assert_eq!(calling.call(&Call::Status), Err(Fault::Refused(said.clone())));
    assert_eq!(rig.home.clock.now().since(begun), REACH);
    assert_eq!(calling.reach(&Call::Stop), Err(Fault::Refused(said)));
    assert_eq!(engines.started(), 0);
    drop(engine);
    assert_eq!(calling.reach(&Call::Stop), Ok(None));
    Ok(())
}

#[test]
fn an_engine_that_has_taken_its_door_back_and_still_holds_the_home_is_ending_and_no_older_sift() -> Tested {
    let Succeeded { rig, engine, _left } = Succeeded::new()?;
    let engines = Engines::new();
    let withdrawn = Arc::new(Mutex::new(None));
    let (kept, told) = (rig.home.clone(), Arc::clone(&withdrawn));
    let home = waited_through(&rig.home, move || *locked(&told) = Some(kept.remove(DOOR)));
    let said = format!("the engine of {} is ending and still holds it: try again in a moment", home.folder.display());
    assert_eq!(caller(&home, &engines).call(&Call::Status), Err(Fault::Unreachable(said)));
    assert_eq!(*locked(&withdrawn), Some(Ok(())));
    assert_eq!(engines.started(), 0);
    drop(engine);
    Ok(())
}

#[test]
fn a_door_left_behind_is_not_held_against_the_engine_that_has_yet_to_announce_its_own() -> Tested {
    let first = Succeeded::new()?;
    let opened = Arc::new(Mutex::new(None));
    assert_eq!(counted(&first.announcing(&opened).call(&Call::Collections)?), 2);
    let second = Succeeded::new()?;
    let reached = second.announcing(&opened).reach(&Call::Collections)?.ok_or("no answer")?;
    assert_eq!(counted(&reached), 2);
    Ok(())
}

#[test]
fn an_engine_that_ends_while_a_caller_waits_for_its_door_makes_room_for_a_fresh_one() -> Tested {
    let Succeeded { rig, engine, _left } = Succeeded::new()?;
    let engines = Engines::new();
    let home = waited_through(&rig.home, move || drop(engine));
    assert_eq!(counted(&caller(&home, &engines).call(&Call::Collections)?), 2);
    assert_eq!(engines.started(), 1);
    Ok(())
}

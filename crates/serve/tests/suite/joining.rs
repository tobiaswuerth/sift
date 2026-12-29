use std::cell::{Cell, RefCell};
use std::time::Duration;

use sift_agent::door::{AGENT_DOOR, AgentDoor, announce};
use sift_encode::WorkerFault;
use sift_engine::home::Home;
use sift_serve::agent::joining::reached_or_started;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_testkit::listen::Acceptor;
use sift_testkit::memory::fail_a_read;

use crate::rig::{Rig, Tested};

const UNSTARTED: &str = "sift's agent, which runs the models, did not open its door within ten seconds: run `sift \
                         agent` by hand to see why";

pub(crate) fn opened(home: &Home, address: &str, listens: Option<&str>) -> Result<(), Failure> {
    let door =
        AgentDoor { address: address.to_owned(), token: "a-token".to_owned(), listens: listens.map(str::to_owned) };
    announce(home.files.as_ref(), &home.folder, &door)
}

#[test]
fn an_agent_that_does_not_open_its_door_within_ten_seconds_is_given_up_on_with_what_to_do() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let (began, starts) = (home.clock.now(), Cell::new(0_u32));
    let start = || {
        starts.set(starts.get().saturating_add(1));
        Ok(())
    };
    let given_up = reached_or_started(&home, &home.folder, &start).err();
    assert_eq!(given_up, Some(WorkerFault::Unreachable(UNSTARTED.to_owned())));
    assert_eq!((home.clock.now().since(began), starts.get()), (Duration::from_secs(10), 1));
    Ok(())
}

#[test]
fn an_agent_whose_program_cannot_be_started_is_told_at_once_with_the_reason() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let began = home.clock.now();
    let unstarted = WorkerFault::Unreachable("no process is left".to_owned());
    let failed = reached_or_started(&home, &home.folder, &|| Err(unstarted.clone())).err();
    assert_eq!((failed, home.clock.now().since(began)), (Some(unstarted), Duration::ZERO));
    Ok(())
}

#[test]
fn a_door_that_a_dead_agent_left_is_withdrawn_and_the_agent_started_anew_is_reached_from_then_on() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let agent = Acceptor::start(drop)?;
    opened(&home, "nowhere", None)?;
    let (held, starts) = (RefCell::new(None), Cell::new(0_u32));
    let start = || {
        starts.set(starts.get().saturating_add(1));
        let ended = |failure: Failure| WorkerFault::Ended(failure.to_string());
        let path = home.folder.join(AGENT_DOOR);
        assert_eq!(home.files.length(&path), Err(Failure::Missing(path)));
        *held.borrow_mut() = Some(Lock::hold(&home.folder).map_err(ended)?);
        opened(&home, &agent.address, None).map_err(ended)
    };
    for _ in 0..2 {
        assert_eq!(reached_or_started(&home, &home.folder, &start)?.token, "a-token");
    }
    assert_eq!(starts.get(), 1);
    Ok(())
}

#[test]
fn a_door_that_cannot_be_read_is_told_and_no_agent_is_started() -> Tested {
    let Rig { home, dir: _dir, files } = Rig::new()?;
    opened(&home, "nowhere", None)?;
    let unread = Failure::Denied(home.folder.join(AGENT_DOOR));
    fail_a_read(&files.faults, AGENT_DOOR, unread.clone());
    let failed = reached_or_started(&home, &home.folder, &|| Err(WorkerFault::Crowded)).err();
    assert_eq!(failed, Some(WorkerFault::Ended(unread.to_string())));
    Ok(())
}

#[test]
fn a_living_agent_whose_door_names_no_address_is_told_as_not_reached_with_the_address_and_the_cause() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    opened(&home, "nowhere", None)?;
    let _alive = Lock::hold(&home.folder)?;
    let failed = reached_or_started(&home, &home.folder, &|| Err(WorkerFault::Crowded)).err();
    let said = "the agent nowhere that runs the models could not be reached: invalid socket address";
    assert_eq!(failed, Some(WorkerFault::Ended(said.to_owned())));
    Ok(())
}

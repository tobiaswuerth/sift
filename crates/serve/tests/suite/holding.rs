use std::cell::Cell;
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sift_agent::door::{AGENT_DOOR, withdraw};
use sift_core::held::locked;
use sift_core::time::{Clock, Moment};
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_proto::agent::{AgentHeld, AgentTold, CloseAnswer};
use sift_proto::asks::EngineAsk;
use sift_proto::stream::{receive, send};
use sift_serve::agent::holding::{AGENT_TOKEN, FolderClaim, agent_listens, claimed, ended, kept_token};
use sift_serve::agent::parting::Parting;
use sift_store::failure::Failure;
use sift_store::lock::Lock;
use sift_testkit::clock::{Eventful, Still};
use sift_testkit::listen::Acceptor;
use sift_testkit::memory::fail_a_read;

use crate::joining::opened;
use crate::rig::{Rig, Tested};

const STAYS: &str = "the agent did not end within ten seconds: it may still be closing its model workers; look again, \
                     and end its process by hand if it stays";
const TEN_SECONDS: Duration = Duration::from_secs(10);
const ONE_LOOK: Duration = Duration::from_millis(50);

type Asked = Arc<Mutex<Vec<EngineAsk>>>;

struct OldAgent {
    door: Acceptor,
    asked: Asked,
}

fn agent(answer: impl Fn(&mut TcpStream) + Send + Sync + 'static) -> std::io::Result<OldAgent> {
    let asked = Asked::default();
    let heard = Arc::clone(&asked);
    let door = Acceptor::start(move |mut stream| {
        locked(&heard).extend(receive::<EngineAsk>(&mut stream).ok().flatten());
        answer(&mut stream);
    })?;
    Ok(OldAgent { door, asked })
}

#[derive(Debug, PartialEq, Eq)]
struct Claimed {
    held: bool,
    replaced: u32,
    took: Duration,
}

fn listening(home: &Home) -> Result<Claimed, Fault> {
    let (began, told) = (home.clock.now(), Cell::new(0_u32));
    let replaced = |_: &Parting| told.set(told.get().saturating_add(1));
    let lock = claimed(home, &home.folder, &FolderClaim::Listening { replaced: &replaced })?;
    Ok(Claimed { held: lock.is_some(), replaced: told.get(), took: home.clock.now().since(began) })
}

fn quiet(home: &Home) -> Result<Claimed, Fault> {
    let began = home.clock.now();
    let lock = claimed(home, &home.folder, &FolderClaim::Quiet)?;
    Ok(Claimed { held: lock.is_some(), replaced: 0, took: home.clock.now().since(began) })
}

#[test]
fn a_free_folder_is_taken_at_once_and_a_held_one_without_a_door_is_given_up_on_after_ten_seconds() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    assert_eq!(quiet(&home)?, Claimed { held: true, replaced: 0, took: Duration::ZERO });
    assert_eq!(listening(&home)?, Claimed { held: true, replaced: 0, took: Duration::ZERO });
    let _held = Lock::hold(&home.folder)?;
    assert_eq!(quiet(&home)?, Claimed { held: false, replaced: 0, took: TEN_SECONDS });
    assert_eq!(listening(&home)?, Claimed { held: false, replaced: 0, took: TEN_SECONDS });
    Ok(())
}

#[test]
fn a_folder_that_cannot_be_locked_fails_the_claim_with_the_reason() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    std::fs::create_dir_all(home.folder.join("LOCK"))?;
    let why = Lock::hold(&home.folder).err().ok_or("a lock that is a folder")?;
    assert_eq!(quiet(&home).err(), Some(Fault::from(why)));
    Ok(())
}

#[test]
fn a_held_folder_whose_door_appears_is_left_to_its_agent_as_soon_as_the_door_is_seen() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    for claim in [quiet, listening] {
        withdraw(home.files.as_ref(), &home.folder)?;
        let folder = home.clone();
        let appearing = move || drop(opened(&folder, "127.0.0.1:1", Some("192.0.2.1:7000")));
        let clock: Arc<dyn Clock> = Arc::new(Eventful::at_first_rest(Box::new(appearing)));
        assert_eq!(claim(&Home { clock, ..home.clone() })?, Claimed { held: false, replaced: 0, took: ONE_LOOK });
    }
    Ok(())
}

#[test]
fn an_agent_that_listens_to_nobody_is_ended_by_one_that_listens_and_kept_by_one_that_does_not() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let (held, leaving) = (Mutex::new(Some(Lock::hold(&home.folder)?)), home.clone());
    let old = agent(move |_| {
        withdraw(leaving.files.as_ref(), &leaving.folder).ok();
        locked(&held).take();
    })?;
    opened(&home, &old.door.address, None)?;
    assert_eq!(quiet(&home)?, Claimed { held: false, replaced: 0, took: Duration::ZERO });
    assert_eq!(*locked(&old.asked), []);
    assert_eq!(listening(&home)?, Claimed { held: true, replaced: 1, took: ONE_LOOK });
    assert_eq!(*locked(&old.asked), [EngineAsk::Close { token: "a-token".to_owned() }]);
    Ok(())
}

#[test]
fn an_agent_that_takes_the_place_of_another_is_told_what_that_one_held() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let (held, leaving) = (Mutex::new(Some(Lock::hold(&home.folder)?)), home.clone());
    let holding = AgentHeld { engines: 2, calls: 3, ..AgentHeld::default() };
    let answer = CloseAnswer::Held(holding.clone());
    let old = agent(move |stream| {
        drop(send(stream, &answer));
        withdraw(leaving.files.as_ref(), &leaving.folder).ok();
        locked(&held).take();
    })?;
    opened(&home, &old.door.address, None)?;
    let told = Mutex::new(Vec::new());
    let replaced = |parting: &Parting| locked(&told).push(parting.clone());
    let lock = claimed(&home, &home.folder, &FolderClaim::Listening { replaced: &replaced })?;
    assert_eq!((lock.is_some(), locked(&told).as_slice()), (true, [Parting::Held(holding)].as_slice()));
    Ok(())
}

struct Leaving {
    still: Still,
    looks: AtomicU64,
    held: Mutex<Option<Lock>>,
}

impl Clock for Leaving {
    fn now(&self) -> Moment {
        if self.looks.fetch_add(1, Ordering::SeqCst) > 0 {
            locked(&self.held).take();
        }
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        self.still.rest(span);
    }
}

#[test]
fn an_agent_that_is_gone_before_it_could_be_ended_leaves_the_folder_and_none_is_said_to_be_replaced() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    opened(&home, "nowhere", None)?;
    let held = Mutex::new(Some(Lock::hold(&home.folder)?));
    let clock = Arc::new(Leaving { still: Still::default(), looks: AtomicU64::new(0), held });
    let mut replaced = Cell::new(false);
    let told = |_: &Parting| replaced.set(true);
    let leaving = Home { clock, ..home.clone() };
    let lock = claimed(&leaving, &home.folder, &FolderClaim::Listening { replaced: &told })?;
    assert_eq!(Lock::hold(&home.folder).err(), Some(Failure::Owned(home.folder.clone())));
    drop(lock);
    assert!(!*replaced.get_mut());
    let door = home.folder.join(AGENT_DOOR);
    assert_eq!(home.files.length(&door), Err(Failure::Missing(door)));
    Ok(())
}

#[test]
fn with_no_door_or_the_door_of_a_dead_agent_there_is_none_to_end() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    assert_eq!(ended(&home, &home.folder), Ok(Parting::Unneeded));
    opened(&home, "nowhere", None)?;
    assert_eq!(ended(&home, &home.folder), Ok(Parting::Unneeded));
    let door = home.folder.join(AGENT_DOOR);
    assert_eq!(home.files.length(&door), Err(Failure::Missing(door)));
    Ok(())
}

#[test]
fn an_agent_whose_door_another_one_took_before_the_next_look_has_ended() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    let successor = home.clone();
    let old = agent(move |_| drop(opened(&successor, "127.0.0.1:1", None)))?;
    opened(&home, &old.door.address, None)?;
    let began = home.clock.now();
    assert_eq!((ended(&home, &home.folder), home.clock.now().since(began)), (Ok(Parting::Untold), Duration::ZERO));
    Ok(())
}

#[test]
fn an_agent_that_tells_what_it_held_before_it_ends_is_told_of_with_that() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    let (leaving, told) = (home.clone(), AgentHeld { engines: 2, calls: 3, ..AgentHeld::default() });
    let answer = CloseAnswer::Held(told.clone());
    let old = agent(move |stream| {
        drop(send(stream, &answer));
        withdraw(leaving.files.as_ref(), &leaving.folder).ok();
    })?;
    opened(&home, &old.door.address, None)?;
    assert_eq!(ended(&home, &home.folder), Ok(Parting::Held(told)));
    Ok(())
}

#[test]
fn an_agent_killed_after_it_was_asked_to_end_has_ended_and_its_door_is_taken_away() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let held = Mutex::new(Some(Lock::hold(&home.folder)?));
    let killed = agent(move |_| drop(locked(&held).take()))?;
    opened(&home, &killed.door.address, None)?;
    assert_eq!(ended(&home, &home.folder), Ok(Parting::Untold));
    let door = home.folder.join(AGENT_DOOR);
    assert_eq!(home.files.length(&door), Err(Failure::Missing(door)));
    Ok(())
}

struct GoneSoon {
    still: Still,
    leaves: Mutex<Option<Lock>>,
    rests: AtomicU64,
}

impl Clock for GoneSoon {
    fn now(&self) -> Moment {
        self.still.now()
    }

    fn rest(&self, span: Duration) {
        if self.rests.fetch_add(1, Ordering::SeqCst) > 0 {
            locked(&self.leaves).take();
        }
        self.still.rest(span);
    }
}

#[test]
fn an_agent_that_is_gone_before_it_can_be_asked_to_end_has_ended() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    opened(&home, "nowhere", None)?;
    let leaves = Mutex::new(Some(Lock::hold(&home.folder)?));
    let clock = Arc::new(GoneSoon { still: Still::default(), leaves, rests: AtomicU64::new(0) });
    let began = clock.now();
    let leaving = Home { clock: Arc::<GoneSoon>::clone(&clock), ..home.clone() };
    assert_eq!(ended(&leaving, &home.folder), Ok(Parting::Untold));
    assert_eq!(clock.now().since(began), ONE_LOOK.saturating_mul(2));
    Ok(())
}

#[test]
fn an_agent_that_stays_and_cannot_be_asked_to_end_fails_the_ending_with_the_reason_after_ten_seconds() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    opened(&home, "nowhere", None)?;
    let began = home.clock.now();
    let why = "invalid socket address".to_owned();
    assert_eq!(ended(&home, &home.folder), Err(Fault::Failed(why)));
    assert_eq!(home.clock.now().since(began), TEN_SECONDS);
    Ok(())
}

#[test]
fn an_agent_listens_only_where_its_door_names_the_address_that_other_machines_reach() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    assert_eq!(agent_listens(&home, &home.folder), Ok(false));
    opened(&home, "127.0.0.1:1", None)?;
    assert_eq!(agent_listens(&home, &home.folder), Ok(false));
    opened(&home, "127.0.0.1:1", Some("192.0.2.1:7000"))?;
    assert_eq!(agent_listens(&home, &home.folder), Ok(true));
    Ok(())
}

#[test]
fn an_agent_that_does_not_end_within_ten_seconds_is_told_with_what_to_do() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    let staying = agent(|_| {})?;
    opened(&home, &staying.door.address, None)?;
    let began = home.clock.now();
    assert_eq!(ended(&home, &home.folder), Err(Fault::Failed(STAYS.to_owned())));
    assert_eq!(home.clock.now().since(began), TEN_SECONDS);
    Ok(())
}

#[test]
fn an_agent_whose_door_cannot_be_read_any_more_fails_the_ending_with_that_reason_after_ten_seconds() -> Tested {
    let Rig { home, dir: _dir, files } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    let (breaking, folder) = (Arc::clone(&files), home.clone());
    let lost = agent(move |_| {
        breaking.faults.crash_at(0);
        folder.files.settle(&folder.folder).ok();
    })?;
    opened(&home, &lost.door.address, None)?;
    let began = home.clock.now();
    let failed = ended(&home, &home.folder);
    let why = home.files.length(&home.folder.join(AGENT_DOOR)).err().ok_or("files that are gone")?;
    assert_eq!((failed, home.clock.now().since(began)), (Err(Fault::from(why)), TEN_SECONDS));
    Ok(())
}

#[test]
fn an_agent_that_refuses_to_end_is_told_with_its_reason() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let _held = Lock::hold(&home.folder)?;
    let refusing =
        agent(|stream| drop(send(stream, &AgentTold::Refused { call: 0, reason: "a wrong token".to_owned() })))?;
    opened(&home, &refusing.door.address, None)?;
    let said = "the agent refused to end: a wrong token".to_owned();
    assert_eq!(ended(&home, &home.folder), Err(Fault::Failed(said)));
    Ok(())
}

#[test]
fn a_token_is_made_once_and_kept_and_one_that_was_written_by_hand_is_taken_without_its_blanks() -> Tested {
    let Rig { home, dir: _dir, .. } = Rig::new()?;
    let made = kept_token(&home, &home.folder)?;
    assert_eq!(made.len(), 48);
    assert_eq!(home.get(AGENT_TOKEN)?, Some(made.clone().into_bytes()));
    assert_eq!(kept_token(&home, &home.folder)?, made);
    home.put(AGENT_TOKEN, b" by-hand \r\n")?;
    assert_eq!(kept_token(&home, &home.folder)?, "by-hand");
    home.put(AGENT_TOKEN, b" \n")?;
    assert_eq!(kept_token(&home, &home.folder)?.len(), 48);
    Ok(())
}

#[test]
fn a_token_file_that_cannot_be_read_is_told_and_no_token_is_made() -> Tested {
    let Rig { home, dir: _dir, files } = Rig::new()?;
    home.put(AGENT_TOKEN, b"kept")?;
    let path = home.folder.join(AGENT_TOKEN);
    fail_a_read(&files.faults, AGENT_TOKEN, Failure::Denied(path.clone()));
    assert_eq!(kept_token(&home, &home.folder), Err(Fault::from(Failure::Denied(path.clone()))));
    assert_eq!(kept_token(&home, &home.folder)?, "kept");
    files.faults.crash_at(0);
    home.files.settle(&home.folder).ok();
    let why = home.files.length(&path).err().ok_or("files that are gone")?;
    assert_eq!(kept_token(&home, &home.folder), Err(Fault::from(why)));
    Ok(())
}

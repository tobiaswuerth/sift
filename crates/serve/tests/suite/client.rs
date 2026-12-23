use std::sync::Arc;
use std::thread;
use std::time::Duration;

use sift_engine::call::{Call, Searched};
use sift_engine::door::DOOR;
use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_engine::reply::Reply;
use sift_serve::client::Caller;
use sift_testkit::wire::{Canned, Fixed, free_address};

use crate::rig::{Engines, Rig, Tested, caller, door_of};

fn names(reply: Reply) -> Vec<String> {
    let Reply::Collections(listed) = reply else { return Vec::new() };
    listed.into_iter().map(|one| one.name).collect()
}

fn door_text(address: &str, token: &str) -> String {
    format!("{{\"address\":\"{address}\",\"token\":\"{token}\"}}")
}

#[test]
fn with_no_engine_running_a_caller_starts_one_and_a_second_call_reaches_it() -> Tested {
    let rig = Rig::seeded()?;
    let engines = Engines::new();
    let first = caller(&rig.home, &engines);
    assert_eq!(rig.home.get(DOOR)?, None);
    let Reply::Status(status) = first.call(&Call::Status)? else { return Err("no status".into()) };
    let (address, token) = door_of(&rig.home)?;
    assert_eq!(status.home, rig.home.folder.to_string_lossy());
    assert_eq!(status.door, Some(address));
    assert_eq!(token.len(), 48);
    assert_eq!(names(first.call(&Call::Collections)?), ["alpha", "beta"]);
    let second = caller(&rig.home, &engines);
    assert_eq!(names(second.call(&Call::Collections)?), ["alpha", "beta"]);
    assert_eq!(engines.started(), 1);
    Ok(())
}

#[test]
fn a_door_file_that_nobody_listens_at_is_replaced_by_a_fresh_engine() -> Tested {
    let rig = Rig::seeded()?;
    let dead = door_text(&free_address()?, "old");
    rig.home.put(DOOR, dead.as_bytes())?;
    let engines = Engines::new();
    assert_eq!(names(caller(&rig.home, &engines).call(&Call::Collections)?), ["alpha", "beta"]);
    let (address, token) = door_of(&rig.home)?;
    assert_ne!(token, "old");
    assert!(!dead.contains(&address), "the door file names the new engine");
    assert_eq!(engines.started(), 1);
    Ok(())
}

#[test]
fn a_door_file_that_is_not_a_door_is_taken_for_no_door() -> Tested {
    let junk = [
        "",
        "not json",
        "[]",
        "{\"address\":\"a\"}",
        "{\"address\":\"a\",\"token\":\"t\",\"x\":1}",
        "{\"address\":5,\"token\":\"t\"}",
    ];
    for text in junk {
        let rig = Rig::seeded()?;
        rig.home.put(DOOR, text.as_bytes())?;
        let engines = Engines::new();
        assert_eq!(names(caller(&rig.home, &engines).call(&Call::Collections)?), ["alpha", "beta"], "{text}");
        assert_eq!(engines.started(), 1, "{text}");
    }
    Ok(())
}

#[test]
fn a_door_that_answers_with_an_error_is_reported_and_not_replaced() -> Tested {
    let rig = Rig::seeded()?;
    let other = Fixed::start(Vec::new())?;
    let door = door_text(&other.address, "t");
    rig.home.put(DOOR, door.as_bytes())?;
    let engines = Engines::new();
    let answered = caller(&rig.home, &engines).call(&Call::Status);
    assert_eq!(answered, Err(Fault::Refused("no such route".to_owned())));
    assert_eq!(rig.home.get(DOOR)?, Some(door.into_bytes()));
    assert_eq!((other.seen().len(), engines.started()), (1, 0));
    Ok(())
}

#[test]
fn an_error_of_the_engine_comes_back_as_the_same_fault_for_every_caller() -> Tested {
    let rig = Rig::seeded()?;
    let engines = Engines::new();
    let searching = Call::Search(Searched {
        queries: vec!["wireguard".to_owned()],
        filter: None,
        collections: vec!["zeta".to_owned()],
        size: 4_000,
        compact: false,
        fields: Vec::new(),
        deadline: None,
        timed: false,
    });
    let wanted = Err(Fault::Refused("there is no collection `zeta`: the collections are alpha, beta".to_owned()));
    assert_eq!(caller(&rig.home, &engines).call(&searching), wanted);
    assert_eq!(caller(&rig.home, &engines).call(&searching), wanted);
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_refused_with_what_to_do_and_starts_nothing() -> Tested {
    let rig = Rig::new()?;
    rig.home.put("holiday.jpg", b"x")?;
    let engines = Engines::new();
    let refused = caller(&rig.home, &engines).call(&Call::Status);
    let folder = rig.home.folder.display();
    let reason =
        format!("{folder} holds `holiday.jpg` but no sift.toml, so it is no sift 4 home: give an empty or new folder");
    assert_eq!(refused, Err(Fault::Refused(reason)));
    assert_eq!((rig.home.get(DOOR)?, engines.started()), (None, 0));
    Ok(())
}

#[test]
fn a_starter_that_fails_has_its_fault_passed_on() -> Tested {
    let rig = Rig::seeded()?;
    let failing = Caller::new(rig.home, Arc::new(|_: &Home| Err(Fault::Failed("no process".to_owned()))));
    assert_eq!(failing.call(&Call::Status), Err(Fault::Failed("no process".to_owned())));
    Ok(())
}

#[test]
fn an_engine_that_never_opens_its_door_is_given_up_on_after_the_reach() -> Tested {
    let rig = Rig::seeded()?;
    let idle = Caller::new(rig.home.clone(), Arc::new(|_: &Home| Ok(())));
    let folder = rig.home.folder.display();
    let said = format!("the engine of {folder} did not open its door: run `sift serve` to see why");
    let started = rig.home.clock.now();
    assert_eq!(idle.call(&Call::Status), Err(Fault::Unreachable(said)));
    assert_eq!(rig.home.clock.now().since(started), Duration::from_secs(20));
    Ok(())
}

#[test]
fn reach_answers_only_a_running_engine() -> Tested {
    let rig = Rig::seeded()?;
    let engines = Engines::new();
    let reaching = caller(&rig.home, &engines);
    assert_eq!(reaching.reach(&Call::Collections), Ok(None));
    reaching.call(&Call::Status)?;
    let reached = reaching.reach(&Call::Collections).map(|reply| reply.map(names));
    assert_eq!(reached, Ok(Some(vec!["alpha".to_owned(), "beta".to_owned()])));
    assert_eq!(engines.started(), 1);
    Ok(())
}

#[test]
fn a_door_whose_engine_ends_before_answering_is_left_and_the_call_made_again() -> Tested {
    let rig = Rig::seeded()?;
    let ending = Canned::start(Vec::new(), Duration::ZERO)?;
    rig.home.put(DOOR, door_text(&ending.address, "t").as_bytes())?;
    let engines = Engines::new();
    assert_eq!(names(caller(&rig.home, &engines).call(&Call::Collections)?), ["alpha", "beta"]);
    assert_ne!(door_of(&rig.home)?.0, ending.address);
    Ok(())
}

#[test]
fn callers_racing_for_a_new_home_all_get_an_answer_from_the_one_engine() -> Tested {
    let rig = Rig::seeded()?;
    let engines = Engines::new();
    let shared = Arc::new(caller(&rig.home, &engines));
    let answers: Vec<_> = (0..4)
        .map(|_| {
            let shared = Arc::clone(&shared);
            thread::spawn(move || shared.call(&Call::Collections))
        })
        .collect();
    for answer in answers {
        assert_eq!(names(answer.join().map_err(|_panicked| "a call panicked")??), ["alpha", "beta"]);
    }
    assert_eq!(engines.started(), 1);
    Ok(())
}

#[test]
fn a_door_that_answers_something_else_than_http_is_reported_and_not_replaced() -> Tested {
    let rig = Rig::seeded()?;
    let odd = Canned::start(b"HTTP/1.1 abc X\r\nContent-Length: 0\r\n\r\n".to_vec(), Duration::ZERO)?;
    let door = door_text(&odd.address, "t");
    rig.home.put(DOOR, door.as_bytes())?;
    let engines = Engines::new();
    let Err(Fault::Failed(said)) = caller(&rig.home, &engines).call(&Call::Status) else {
        return Err("an odd door was taken".into());
    };
    assert!(said.starts_with(&format!("{} broke off the call: ", odd.address)), "{said}");
    assert_eq!((rig.home.get(DOOR)?, engines.started()), (Some(door.into_bytes()), 0));
    Ok(())
}

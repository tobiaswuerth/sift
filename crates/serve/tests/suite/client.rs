use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use sift_engine::call::{Call, Searched};
use sift_engine::door::{DOOR, confide, vacated};
use sift_engine::fault::Fault;
use sift_engine::home::{DOORLESS, Home};
use sift_engine::reply::Reply;
use sift_serve::client::Caller;
use sift_testkit::clock::Eventful;
use sift_testkit::listen::Acceptor;
use sift_testkit::wire::{Canned, Fixed, Route};
use tokio::net::TcpSocket;

use crate::rig::{Engines, Hosted, MARK, Rig, Tested, caller, door_of, door_text};

const HELD_OPEN: Duration = Duration::from_secs(30);
const A_MOMENT: Duration = Duration::from_millis(500);

fn names(reply: Reply) -> Vec<String> {
    let Reply::Collections(listed) = reply else { return Vec::new() };
    listed.into_iter().map(|one| one.name).collect()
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

fn assert_replaced(address: &str, told: &str) -> Tested {
    let rig = Rig::seeded()?;
    let dead = door_text(address, "old");
    rig.home.put(DOOR, dead.as_bytes())?;
    let engines = Engines::new();
    let calling = Caller::asking(rig.home.clone(), engines.starter(), A_MOMENT);
    assert_eq!(names(calling.call(&Call::Collections)?), ["alpha", "beta"], "{told}");
    let (fresh, token) = door_of(&rig.home)?;
    assert_ne!((fresh.as_str(), token.as_str()), (address, "old"), "the door file names the new engine: {told}");
    assert_eq!(engines.started(), 1, "{told}");
    Ok(())
}

#[test]
fn a_door_file_that_nobody_listens_at_is_replaced_by_a_fresh_engine() -> Tested {
    let held = TcpSocket::new_v4()?;
    held.bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))?;
    assert_replaced(&held.local_addr()?.to_string(), "an address that is held and not listened at")
}

#[test]
fn a_door_file_answered_by_another_program_is_replaced_by_a_fresh_engine() -> Tested {
    let answers: [&[u8]; 7] = [
        b"HTTP/1.1 abc X\r\nContent-Length: 0\r\n\r\n",
        b"\x00\x01\x02 no protocol of ours \xff\r\n\r\n",
        b"HTTP/2.0 200 OK\r\n\r\n",
        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nhi",
        b"HTTP/1.1 200 OK\r\nServer: another/1.0\r\nContent-Length: 18\r\n\r\n{\"collections\":[]}",
        b"HTTP/1.1 401 Unauthorized\r\nContent-Length: 17\r\n\r\n{\"error\":\"token\"}",
        b"HTTP/1.1 503 Busy\r\nServer: sifter\r\nContent-Length: 0\r\n\r\n",
    ];
    for answer in answers {
        let other = Canned::start(answer.to_vec(), Duration::ZERO)?;
        assert_replaced(&other.address, &String::from_utf8_lossy(answer))?;
    }
    Ok(())
}

#[test]
fn a_door_file_whose_program_speaks_first_or_hangs_up_at_once_is_replaced_by_a_fresh_engine() -> Tested {
    let greeting = Acceptor::start(|mut stream: TcpStream| {
        stream.write_all(b"220 mail.example.org ready\r\n").ok();
    })?;
    assert_replaced(&greeting.address, "a program that greets before it is asked")?;
    let closing = Acceptor::start(drop)?;
    assert_replaced(&closing.address, "a program that closes at once")
}

#[test]
fn an_answer_of_another_program_is_left_before_its_body_is_waited_for() -> Tested {
    let endless = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\ndata: 1\n\n".to_vec();
    assert_replaced(&Canned::start(endless, HELD_OPEN)?.address, "an answer without an end")
}

#[test]
fn a_door_that_promises_more_than_is_read_is_reported_and_not_replaced() -> Tested {
    let rig = Rig::seeded()?;
    let flood = b"HTTP/1.1 200 OK\r\nServer: sift\r\nContent-Length: 67108865\r\n\r\n".to_vec();
    let flooding = Canned::marked(MARK, flood, Duration::ZERO)?;
    let door = door_text(&flooding.address, "t");
    rig.home.put(DOOR, door.as_bytes())?;
    let engines = Engines::new();
    let reason = format!("{} promised more than 64 MiB: none of it is read", flooding.address);
    assert_eq!(caller(&rig.home, &engines).call(&Call::Status), Err(Fault::Failed(reason)));
    assert_eq!((rig.home.get(DOOR)?, engines.started()), (Some(door.into_bytes()), 0));
    Ok(())
}

#[test]
fn a_door_that_refuses_the_token_is_reported_and_not_replaced() -> Tested {
    let hosted = Hosted::new()?;
    let kept = String::from_utf8(hosted.rig.home.get(DOOR)?.ok_or("a door file")?)?;
    let door = kept.replace(&hosted.token, "another token");
    hosted.rig.home.put(DOOR, door.as_bytes())?;
    let engines = Engines::new();
    let refused = caller(&hosted.rig.home, &engines).call(&Call::Collections);
    let reason = "the token is missing or wrong: send Authorization: Bearer TOKEN".to_owned();
    assert_eq!(refused, Err(Fault::Refused(reason)));
    assert_eq!((hosted.rig.home.get(DOOR)?, engines.started()), (Some(door.into_bytes()), 0));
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
        "{\"address\":\"a\",\"token\":\"t\",\"mark\":5}",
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
    let shown = Route { path: "/v1/mark", status: 200, body: format!("{{\"mark\":\"{MARK}\"}}") };
    let other = Fixed::start(vec![shown])?;
    let door = door_text(&other.address, "t");
    rig.home.put(DOOR, door.as_bytes())?;
    let engines = Engines::new();
    let answered = caller(&rig.home, &engines).call(&Call::Status);
    assert_eq!(answered, Err(Fault::Refused("no such route".to_owned())));
    assert_eq!(rig.home.get(DOOR)?, Some(door.into_bytes()));
    assert_eq!((other.seen().len(), engines.started()), (2, 0));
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
    let wanted = Err(Fault::Misasked("there is no collection `zeta`: the collections are alpha, beta".to_owned()));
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
fn an_engine_that_could_not_start_is_told_at_once_with_the_reason_it_left() -> Tested {
    let rig = Rig::seeded()?;
    let failing = Caller::new(rig.home.clone(), Arc::new(|home: &Home| confide(home, "the network door is taken")));
    let folder = rig.home.folder.display();
    let said = format!("the engine of {folder} could not start: the network door is taken");
    let started = rig.home.clock.now();
    assert_eq!(failing.call(&Call::Status), Err(Fault::Unreachable(said)));
    assert_eq!(rig.home.clock.now().since(started), Duration::ZERO);
    Ok(())
}

#[test]
fn the_reason_of_an_earlier_start_is_forgotten_by_the_next_one() -> Tested {
    let rig = Rig::seeded()?;
    confide(&rig.home, "the network door is taken")?;
    let engines = Engines::new();
    assert_eq!(names(caller(&rig.home, &engines).call(&Call::Collections)?), ["alpha", "beta"]);
    assert_eq!((engines.started(), rig.home.get(DOORLESS)?), (1, None));
    Ok(())
}

#[test]
fn an_engine_that_ends_in_the_middle_of_the_call_that_started_it_is_reported_at_once() -> Tested {
    let rig = Rig::seeded()?;
    let ending = Acceptor::start(drop)?;
    let door = door_text(&ending.address, "fresh");
    let opening = Caller::new(rig.home.clone(), Arc::new(move |home: &Home| home.put(DOOR, door.as_bytes())));
    let folder = rig.home.folder.display();
    let said = format!("the engine of {folder} ended before it answered: run `sift serve` to see why");
    let started = rig.home.clock.now();
    assert_eq!(opening.call(&Call::Status), Err(Fault::Unreachable(said)));
    assert_eq!(rig.home.clock.now().since(started), Duration::ZERO);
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
    let ending = Canned::marked(MARK, Vec::new(), Duration::ZERO)?;
    rig.home.put(DOOR, door_text(&ending.address, "t").as_bytes())?;
    let engines = Engines::new();
    assert_eq!(names(caller(&rig.home, &engines).call(&Call::Collections)?), ["alpha", "beta"]);
    assert_ne!(door_of(&rig.home)?.0, ending.address);
    Ok(())
}

#[test]
fn a_door_whose_engine_ends_in_the_middle_of_its_answer_is_left_and_the_call_made_again() -> Tested {
    let begun = b"HTTP/1.1 200 OK\r\nServer: sift\r\nContent-Length: 18\r\n\r\n{\"coll".to_vec();
    assert_replaced(&Canned::marked(MARK, begun, Duration::ZERO)?.address, "an answer that breaks off")
}

fn left_for_another(home: &Home, ended: &str) -> Result<Home, Box<dyn std::error::Error>> {
    home.put(DOOR, door_text(ended, "first").as_bytes())?;
    let (held, folder, second) = (vacated(home)?, home.clone(), door_text(ended, "second"));
    let event = move || {
        folder.put(DOOR, second.as_bytes()).ok();
        drop(held);
    };
    Ok(Home { clock: Arc::new(Eventful::at_first_rest(Box::new(event))), ..home.clone() })
}

#[test]
fn an_engine_of_another_caller_that_ends_before_it_answers_is_left_too() -> Tested {
    let ended = Canned::start(Vec::new(), Duration::ZERO)?;
    let (reaching, calling, engines) = (Rig::seeded()?, Rig::seeded()?, Engines::new());
    let left = left_for_another(&reaching.home, &ended.address)?;
    assert_eq!(caller(&left, &engines).reach(&Call::Collections), Ok(None));
    assert_eq!(engines.started(), 0);
    let home = left_for_another(&calling.home, &ended.address)?;
    assert_eq!(names(caller(&home, &engines).call(&Call::Collections)?), ["alpha", "beta"]);
    assert_eq!(engines.started(), 1);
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

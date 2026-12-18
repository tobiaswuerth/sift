use std::sync::Arc;
use std::thread;

use sift_core::time::Clock;
use sift_serve::call::{Call, Searched};
use sift_serve::client::Caller;
use sift_serve::door::DOOR;
use sift_serve::home::{Config, Home};
use sift_store::disk::Disk;
use sift_testkit::clock::{Ticking, until};
use sift_testkit::wire::{Fixed, free_address};

use crate::common::{Site, Tested, at, door_of, folders, json, options};

fn caller(home: &Home) -> Caller {
    Caller::new(home.clone(), options())
}

fn searching(collections: &[&str]) -> Call {
    let collections = collections.iter().map(|name| (*name).to_owned()).collect();
    Call::Search(Searched {
        queries: vec!["wireguard".to_owned()],
        filter: None,
        collections,
        size: 4_000,
        deadline: None,
    })
}

fn home_with_notes(site: &Site) -> Result<Home, Box<dyn std::error::Error>> {
    let (alpha, beta) = site.notes()?;
    let home = site.home("home");
    home.write(&folders(&[("alpha", &alpha), ("beta", &beta)]))?;
    Ok(home)
}

#[test]
fn with_no_engine_running_a_caller_hosts_one_and_leaves_a_door_until_it_is_dropped() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    assert_eq!(home.get(DOOR)?, None);
    let first = caller(&home);
    let status = json(&first.call(&Call::Status)?)?;
    assert_eq!(at(&status, "/home"), home.folder.to_string_lossy());
    let (address, token) = door_of(&home)?;
    assert_eq!(at(&status, "/door"), address);
    assert_ne!(token.len(), 0);
    assert_eq!(first.hosting(), None);
    drop(first);
    assert_eq!(home.get(DOOR)?, None);
    Ok(())
}

#[test]
fn a_second_caller_in_the_same_process_reaches_the_first_through_its_door() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let first = caller(&home);
    first.call(&Call::Status)?;
    let door = door_of(&home)?;
    let second = caller(&home);
    let status = json(&second.call(&Call::Status)?)?;
    assert_eq!(at(&status, "/door"), door.0);
    let synced = json(&second.call(&Call::Sync(sift_serve::call::Syncing {
        collections: Vec::new(),
        wait: sift_serve::call::Wait::Words,
        patience: std::time::Duration::from_secs(30),
    }))?)?;
    assert_eq!(at(&synced, "/synced/0/state"), "done");
    let found = json(&first.call(&searching(&[]))?)?;
    assert!(at(&found, "/hits/0/at").contains("vpn.md") || at(&found, "/hits/0/at").contains("rotate.txt"), "{found}");
    drop(second);
    assert_eq!(door_of(&home)?, door, "a caller that hosts nothing leaves the door of the first alone");
    Ok(())
}

#[test]
fn a_door_file_that_nobody_listens_at_is_replaced_by_a_fresh_host() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let dead = format!("{{\"address\":\"{}\",\"token\":\"old\"}}", free_address()?);
    home.put(DOOR, dead.as_bytes())?;
    let only = caller(&home);
    let collections = json(&only.call(&Call::Collections)?)?;
    assert_eq!(at(&collections, "/collections/0/name"), "alpha");
    let (address, token) = door_of(&home)?;
    assert_ne!(token, "old");
    assert!(!dead.contains(&address), "the door file names the new host, not the stale one");
    Ok(())
}

#[test]
fn a_door_file_that_is_not_a_door_is_taken_for_no_door() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    for junk in [
        "",
        "not json",
        "[]",
        "{\"address\":\"a\"}",
        "{\"address\":\"a\",\"token\":\"t\",\"x\":1}",
        "{\"address\":5,\"token\":\"t\"}",
    ] {
        home.put(DOOR, junk.as_bytes())?;
        let only = caller(&home);
        assert_eq!(at(&json(&only.call(&Call::Collections)?)?, "/collections/1/name"), "beta", "{junk}");
    }
    Ok(())
}

#[test]
fn an_error_reply_comes_back_as_its_message_from_the_hosting_caller_and_from_a_door() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let first = caller(&home);
    let hosted = first.call(&searching(&["zeta"])).err().unwrap_or_default();
    assert_eq!(hosted, "there is no collection `zeta`: the collections are alpha, beta");
    let second = caller(&home);
    assert_eq!(second.call(&searching(&["zeta"])).err().unwrap_or_default(), hosted);
    Ok(())
}

#[test]
fn a_door_that_answers_with_an_error_is_reported_not_replaced() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let other = Fixed::start(Vec::new())?;
    let door = format!("{{\"address\":\"{}\",\"token\":\"t\"}}", other.address);
    home.put(DOOR, door.as_bytes())?;
    let only = caller(&home);
    assert_eq!(only.call(&Call::Status).err().unwrap_or_default(), "no such route");
    assert_eq!(home.get(DOOR)?, Some(door.into_bytes()));
    assert_eq!(other.seen().len(), 1);
    Ok(())
}

#[test]
fn a_folder_that_is_no_home_is_refused_with_what_to_do() -> Tested {
    let site = Site::new()?;
    let home = site.home("home");
    std::fs::create_dir_all(&home.folder)?;
    std::fs::write(home.folder.join("holiday.jpg"), b"x")?;
    let refused = caller(&home).call(&Call::Status).err().unwrap_or_default();
    assert!(refused.contains("no sift 4 home") && refused.contains("empty or new folder"), "{refused}");
    assert_eq!(home.get(DOOR)?, None);
    Ok(())
}

#[test]
fn a_caller_that_hosts_opens_the_network_door_the_config_asks_for() -> Tested {
    let site = Site::new()?;
    let (alpha, _) = site.notes()?;
    let home = site.home("home");
    let listen = free_address()?;
    let mut config: Config = folders(&[("alpha", &alpha)]);
    config.listen = Some(listen.clone());
    config.token = Some("net-secret".to_owned());
    home.write(&config)?;
    let only = caller(&home);
    only.call(&Call::Status)?;
    assert_eq!(only.hosting().map(|place| place.to_string()), Some(listen));
    Ok(())
}

#[test]
fn callers_racing_for_a_new_home_all_get_an_answer_from_the_one_engine() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let shared = Arc::new(caller(&home));
    let answers: Vec<_> = (0..4)
        .map(|_| {
            let shared = Arc::clone(&shared);
            thread::spawn(move || shared.call(&Call::Collections))
        })
        .collect();
    for answer in answers {
        let body = answer.join().map_err(|_| "a call panicked")??;
        assert_eq!(at(&json(&body)?, "/collections/0/name"), "alpha");
    }
    Ok(())
}

#[test]
fn separate_callers_racing_for_a_new_home_agree_on_one_door() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let callers: Vec<Caller> = (0..3).map(|_| caller(&home)).collect();
    let results: Vec<_> = thread::scope(|scope| {
        let handles: Vec<_> = callers.iter().map(|each| scope.spawn(|| each.call(&Call::Status))).collect();
        handles
            .into_iter()
            .map(|handle| handle.join().map_err(|_| "a call panicked".to_owned()).and_then(|done| done))
            .collect()
    });
    let mut homes = Vec::new();
    for result in results {
        homes.push(at(&json(&result?)?, "/home"));
    }
    assert!(homes.iter().all(|seen| *seen == home.folder.to_string_lossy()), "{homes:?}");
    drop(callers);
    until(|| home.get(DOOR).is_ok_and(|door| door.is_none()));
    Ok(())
}

#[test]
fn a_home_owned_by_an_engine_that_hosts_no_door_is_refused_after_the_reach_with_what_to_do() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let _owner = crate::common::opened(&home)?;
    let ticking = Arc::new(Ticking::default());
    ticking.tick(std::time::Duration::from_secs(1));
    let clock: Arc<dyn Clock> = Arc::<Ticking>::clone(&ticking);
    let waiting = Home::new(&home.folder, Arc::new(Disk::new(Arc::clone(&clock))), clock);
    let refused = caller(&waiting).call(&Call::Status).err().unwrap_or_default();
    assert!(
        refused.starts_with("another sift owns ") && refused.ends_with("did not answer: stop it, or wait for it"),
        "{refused}"
    );
    Ok(())
}

#[test]
fn a_door_whose_engine_ends_before_answering_is_left_and_the_call_made_again() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let ending = sift_testkit::wire::Canned::start(Vec::new(), std::time::Duration::ZERO)?;
    home.put(DOOR, format!("{{\"address\":\"{}\",\"token\":\"t\"}}", ending.address).as_bytes())?;
    let only = caller(&home);
    let collections = json(&only.call(&Call::Collections)?)?;
    assert_eq!(at(&collections, "/collections/0/name"), "alpha");
    assert_ne!(door_of(&home)?.0, ending.address);
    Ok(())
}

#[test]
fn a_door_whose_engine_resets_the_call_unread_is_left_and_the_call_made_again() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    home.put(DOOR, format!("{{\"address\":\"{}\",\"token\":\"t\"}}", listener.local_addr()?).as_bytes())?;
    let resetting = thread::spawn(move || -> std::io::Result<()> {
        let (stream, _) = listener.accept()?;
        let mut first = [0_u8; 1];
        stream.peek(&mut first)?;
        // Closed with the call unread, the connection is reset rather than ended.
        drop(stream);
        Ok(())
    });
    let collections = json(&caller(&home).call(&Call::Collections)?)?;
    resetting.join().map_err(|_| "the listener panicked")??;
    assert_eq!(at(&collections, "/collections/0/name"), "alpha");
    Ok(())
}

#[test]
fn a_door_that_dropped_a_call_is_not_called_again_while_the_home_is_owned() -> Tested {
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    home.put(DOOR, format!("{{\"address\":\"{}\",\"token\":\"t\"}}", listener.local_addr()?).as_bytes())?;
    let address = listener.local_addr()?;
    let lock = sift_store::lock::Lock::hold(&home.folder)?;
    let only = caller(&home);
    let accepted = std::sync::atomic::AtomicUsize::new(0);
    let done = std::sync::atomic::AtomicBool::new(false);
    let answered = thread::scope(|scope| {
        let call = scope.spawn(|| only.call(&Call::Collections));
        scope.spawn(|| {
            while let Ok((stream, _)) = listener.accept() {
                if done.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                accepted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(stream);
            }
        });
        until(|| accepted.load(std::sync::atomic::Ordering::SeqCst) > 0);
        // Ten rounds of the caller's 50 ms wait for the owned home: a door called again would show here.
        let rounds = std::time::Instant::now();
        until(|| rounds.elapsed() > std::time::Duration::from_millis(500));
        drop(lock);
        let answered = call.join();
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        std::net::TcpStream::connect(address).ok();
        answered
    });
    answered.map_err(|_| "the call panicked")??;
    assert_eq!(accepted.load(std::sync::atomic::Ordering::SeqCst), 1);
    Ok(())
}

#[test]
fn a_hosting_caller_answers_a_read_while_another_of_its_calls_waits_on_a_slow_remote() -> Tested {
    let route = sift_testkit::wire::Route { path: "/v1/sync", status: 200, body: "{\"synced\": []}".to_owned() };
    let slow = Fixed::slow(vec![route], std::time::Duration::from_secs(1))?;
    let site = Site::new()?;
    let home = home_with_notes(&site)?;
    let remote =
        sift_serve::home::Remote { address: slow.address.clone(), token: "t".to_owned(), collection: "x".to_owned() };
    home.changing(|config| {
        config.collections.insert("far".to_owned(), sift_serve::home::Source::Remote(remote));
        Ok(())
    })?;
    let only = caller(&home);
    only.call(&Call::Collections).ok();
    let waiting = std::sync::atomic::AtomicBool::new(true);
    let syncing = Call::Sync(sift_serve::call::Syncing {
        collections: vec!["far".to_owned()],
        wait: sift_serve::call::Wait::Words,
        patience: std::time::Duration::from_secs(10),
    });
    thread::scope(|scope| -> Result<(), Box<dyn std::error::Error>> {
        let slow_call = scope.spawn(|| {
            only.call(&syncing).ok();
            waiting.store(false, std::sync::atomic::Ordering::SeqCst);
        });
        until(|| !slow.seen().is_empty());
        let reading = Call::Read(sift_serve::call::Reading {
            pointers: vec!["alpha/vpn.md".to_owned()],
            size: 100,
            shape: sift_serve::call::Shape::Lines,
        });
        only.call(&reading)?;
        assert!(waiting.load(std::sync::atomic::Ordering::SeqCst), "the read waited for the slow sync");
        slow_call.join().map_err(|_| "the sync panicked")?;
        Ok(())
    })?;
    Ok(())
}

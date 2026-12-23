use std::cell::RefCell;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitStatus, Stdio};
use std::time::Duration;

use serde_json::json;
use sift_cli::settle::until_idle;
use sift_store::lock::Lock;
use sift_testkit::listen::Acceptor;
use sift_testkit::wire::request;

use crate::rig::{Sandbox, Tested, at, command, hits, json, quiet, refused, sandbox, sift, text, waited};

pub(crate) struct Serving(RefCell<Child>, PathBuf);

impl Serving {
    fn ended(&self) -> bool {
        self.0.borrow_mut().try_wait().ok().flatten().is_some()
    }

    fn stopped(&self) -> Result<Option<ExitStatus>, Box<dyn std::error::Error>> {
        sift(&self.1, &["stop"])?;
        waited(|| self.ended());
        Ok(self.0.borrow_mut().try_wait()?)
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if !matches!(self.stopped(), Ok(Some(_))) {
            self.0.get_mut().kill().ok();
        }
        self.0.get_mut().wait().ok();
    }
}

pub(crate) fn free_address() -> Result<String, std::io::Error> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.to_string())
}

pub(crate) fn serve(home: &Path) -> Result<Serving, Box<dyn std::error::Error>> {
    let child =
        command(Some(home), &["serve"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()?;
    let serving = Serving(RefCell::new(child), home.to_path_buf());
    let door = home.join("door.json");
    waited(|| door.is_file() || serving.ended());
    if !door.is_file() {
        return Err("sift serve did not open its door".into());
    }
    Ok(serving)
}

fn served() -> Result<(Sandbox, String, String), Box<dyn std::error::Error>> {
    let kit = sandbox()?;
    let address = free_address()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    json(&sift(&kit.home, &["door", &address])?)?;
    let granted = json(&sift(&kit.home, &["token", "add", "reader", "--collection", "notes"])?)?;
    let token = at(&granted, "/token").as_str().ok_or("token")?.to_owned();
    Ok((kit, address, token))
}

#[test]
fn a_door_keeps_its_listen_address_on_a_second_call_and_closes_with_off() -> Tested {
    let kit = sandbox()?;
    let first = json(&sift(&kit.home, &["door", "127.0.0.1:0"])?)?;
    assert_eq!(at(&first, "/listen"), json!("127.0.0.1:0"));
    assert_eq!(at(&first, "/token"), json!(null));
    let second = json(&sift(&kit.home, &["door", "127.0.0.1:1"])?)?;
    assert_eq!(at(&second, "/listen"), json!("127.0.0.1:1"));
    let off = json(&sift(&kit.home, &["door", "--off"])?)?;
    assert_eq!(at(&off, "/listen"), json!(null));
    Ok(())
}

#[test]
fn a_second_home_searches_and_reads_through_the_served_homes_network_door() -> Tested {
    let (kit, address, token) = served()?;
    let _serving = serve(&kit.home)?;
    let other = tempfile::tempdir()?;
    let home = other.path().join("home");
    let added = sift(&home, &["add", "papers", "--remote", &address, "--token", &token, "--as", "notes"])?;
    assert_eq!(at(&json(&added)?, "/source"), json!(format!("notes at {address}")));
    let found = json(&sift(&home, &["search", "amber", "--in", "papers"])?)?;
    let pointers = hits(&found);
    assert!(pointers.iter().any(|at| at.contains("harbor.md")), "{found}");
    let first = pointers.first().ok_or("no hit")?;
    let read = json(&sift(&home, &["read", first])?)?;
    assert!(at(&read, "/documents/0/text").as_str().is_some_and(|text| text.contains("amber basalt")), "{read}");
    quiet(&home)?;
    Ok(())
}

#[test]
fn a_token_withdrawn_while_serve_runs_is_refused_at_its_next_call() -> Tested {
    let (kit, address, secret) = served()?;
    let _serving = serve(&kit.home)?;
    assert_eq!(request(&address, "/v1/collections", Some(&secret), "{}")?.status, 200);
    let withdrawn = json(&sift(&kit.home, &["token", "withdraw", "reader"])?)?;
    assert_eq!(at(&withdrawn, "/withdrawn"), json!("reader"));
    let refused_call = request(&address, "/v1/collections", Some(&secret), "{}")?;
    assert_eq!(refused_call.status, 401);
    assert!(refused_call.text().contains("token is missing or wrong"), "{}", refused_call.text());
    Ok(())
}

#[test]
fn a_wrong_token_is_refused_by_the_served_door() -> Tested {
    let (kit, address, _) = served()?;
    let _serving = serve(&kit.home)?;
    let other = tempfile::tempdir()?;
    let home = other.path().join("home");
    sift(&home, &["add", "papers", "--remote", &address, "--token", "wrong", "--as", "notes"])?;
    let found = json(&sift(&home, &["search", "amber", "--in", "papers"])?)?;
    assert_eq!(hits(&found), Vec::<String>::new());
    assert!(at(&found, "/partial").as_str().is_some_and(|note| note.contains("token is missing or wrong")), "{found}");
    let synced = sift(&home, &["sync", "papers"])?;
    assert_eq!(synced.status.code(), Some(1));
    assert_eq!(at(&serde_json::from_slice::<serde_json::Value>(&synced.stdout)?, "/synced/0/state"), json!("failed"));
    quiet(&home)?;
    Ok(())
}

#[test]
fn a_plain_search_in_a_home_that_is_served_answers_through_its_door() -> Tested {
    let (kit, _, _) = served()?;
    let _serving = serve(&kit.home)?;
    let output = sift(&kit.home, &["search", "willow"])?;
    let found = json(&output)?;
    assert!(hits(&found).iter().any(|at| at.contains("valley.md")), "{found}");
    let listed = json(&sift(&kit.home, &["collections"])?)?;
    assert_eq!(at(&listed, "/collections/0/name"), json!("notes"));
    let removed = json(&sift(&kit.home, &["remove", "notes"])?)?;
    assert_eq!(
        at(&removed, "/store_erased"),
        json!(
            "not yet: the running engine holds the home; run `sift stop`, then delete the folder or add the name again"
        )
    );
    Ok(())
}

#[test]
fn stop_ends_a_running_serve_which_removes_its_door_and_frees_the_home() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let serving = serve(&kit.home)?;
    let ended = serving.stopped()?;
    assert!(ended.is_some_and(|status| status.success()), "{ended:?}");
    assert!(!kit.home.join("door.json").exists());
    let after = json(&sift(&kit.home, &["sync", "--wait", "words"])?)?;
    assert_eq!(at(&after, "/synced/0/state"), json!("done"));
    Ok(())
}

#[test]
fn stop_without_a_running_engine_says_so_and_starts_none() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let output = sift(&kit.home, &["stop"])?;
    assert!(output.status.success());
    let said = json(&output)?;
    assert_eq!(at(&said, "/stopping"), json!(null));
    assert!(at(&said, "/why").as_str().is_some_and(|why| why.starts_with("no engine runs for")), "{said}");
    assert!(!kit.home.join("door.json").exists() && !kit.home.join("LOCK").exists());
    Ok(())
}

#[test]
fn stop_tells_an_engine_whose_door_answers_as_another_sift_from_a_door_file_left_behind() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let older = Acceptor::start(|mut caller| {
        let asked = caller.read(&mut [0_u8; 1024]).unwrap_or_default();
        if asked > 0 {
            caller.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}").ok();
        }
    })?;
    let held = Lock::hold(&kit.home)?;
    let doorless = json(&sift(&kit.home, &["stop"])?)?;
    assert!(at(&doorless, "/why").as_str().is_some_and(|why| why.starts_with("no engine runs for")), "{doorless}");
    fs::write(kit.home.join("door.json"), json!({"address": older.address, "token": "t"}).to_string())?;
    let said = format!(
        "sift: an engine holds {}, but its door does not answer as this sift's does: it may be an older sift that \
         still runs: end its process",
        kit.home.display()
    );
    assert_eq!(refused(&sift(&kit.home, &["stop"])?), (Some(1), said));
    drop(held);
    let left = json(&sift(&kit.home, &["stop"])?)?;
    assert!(at(&left, "/why").as_str().is_some_and(|why| why.starts_with("no engine runs for")), "{left}");
    fs::remove_file(kit.home.join("door.json"))?;
    Ok(())
}

#[test]
fn a_name_removed_while_serve_runs_is_taken_again_only_with_a_fresh_store() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    let other = kit.root.join("other");
    std::fs::create_dir_all(&other)?;
    std::fs::write(other.join("moor.md"), "# Moor\n\nheather peat bog.\n")?;
    quiet(&kit.home)?;
    let serving = serve(&kit.home)?;
    let removed = json(&sift(&kit.home, &["remove", "notes"])?)?;
    assert_eq!(
        at(&removed, "/store_erased"),
        json!(
            "not yet: the running engine holds the home; run `sift stop`, then delete the folder or add the name again"
        )
    );
    let (code, said) = refused(&sift(&kit.home, &["add", "notes", &text(&other)])?);
    assert_eq!(code, Some(1));
    assert!(said.contains("still held by the running engine"), "{said}");
    assert_eq!(serving.stopped()?.map(|status| status.code()), Some(Some(0)));
    sift(&kit.home, &["add", "notes", &text(&other)])?;
    assert_eq!(hits(&json(&sift(&kit.home, &["search", "amber"])?)?), Vec::<String>::new());
    sift(&kit.home, &["sync", "--wait", "words"])?;
    assert_eq!(hits(&json(&sift(&kit.home, &["search", "heather"])?)?), ["notes/moor.md:1-3"]);
    Ok(())
}

#[test]
fn stop_answers_that_the_engine_is_stopping_before_serve_ends() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    for _ in 0..3 {
        let serving = serve(&kit.home)?;
        let said = json(&sift(&kit.home, &["stop"])?)?;
        assert_eq!(at(&said, "/stopping"), json!(true), "{said}");
        drop(serving);
    }
    Ok(())
}

#[test]
fn the_idle_loop_waits_for_the_time_left_but_never_longer_than_one_upkeep() {
    let second = Duration::from_secs(1);
    let upkeep = Duration::from_secs(5);
    assert_eq!(until_idle(Some(second * 3), Duration::ZERO), second * 3);
    assert_eq!(until_idle(Some(second * 3), second), second * 2);
    assert_eq!(until_idle(Some(second * 3), second * 3), Duration::ZERO);
    assert_eq!(until_idle(Some(second * 3), second * 9), Duration::ZERO);
    assert_eq!(until_idle(Some(second * 60), second), upkeep);
    assert_eq!(until_idle(None, second), upkeep);
}

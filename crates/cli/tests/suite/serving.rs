use std::cell::RefCell;
use std::fs;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ExitStatus, Stdio};
use std::time::Duration;

use serde_json::json;
use sift_cli::settle::until_idle;
use sift_testkit::listen::Acceptor;
use sift_testkit::wire::request;

use crate::rig::{Sandbox, Tested, at, command, hits, json, led, quiet, refused, sandbox, sift, text, waited};

pub(crate) const ANY_PORT: &str = "127.0.0.1:0";

pub(crate) struct Serving {
    child: RefCell<Child>,
    home: PathBuf,
    pub(crate) network: String,
    _said: BufReader<ChildStderr>,
}

struct Served {
    serving: Serving,
    token: String,
    kit: Sandbox,
}

impl Serving {
    fn ended(&self) -> bool {
        self.child.borrow_mut().try_wait().ok().flatten().is_some()
    }

    fn stopped(&self) -> Result<Option<ExitStatus>, Box<dyn std::error::Error>> {
        sift(&self.home, &["stop"])?;
        waited(|| self.ended());
        Ok(self.child.borrow_mut().try_wait()?)
    }
}

impl Drop for Serving {
    fn drop(&mut self) {
        if !matches!(self.stopped(), Ok(Some(_))) {
            self.child.get_mut().kill().ok();
        }
        self.child.get_mut().wait().ok();
    }
}

fn network_of(said: &mut impl BufRead) -> Result<String, Box<dyn std::error::Error>> {
    let mut told = String::new();
    while said.read_line(&mut told)? > 0 {
        let named = told.split_once("; network door ").and_then(|(_, rest)| rest.split_once("; stop with "));
        if let Some((address, _)) = named {
            return Ok(address.to_owned());
        }
    }
    Err(format!("sift serve did not open its door: {told}").into())
}

pub(crate) fn serve(home: &Path) -> Result<Serving, Box<dyn std::error::Error>> {
    let mut child =
        command(Some(home), &["serve"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
    let mut said = BufReader::new(child.stderr.take().ok_or("the error output")?);
    let network = network_of(&mut said)?;
    Ok(Serving { child: RefCell::new(child), home: home.to_path_buf(), network, _said: said })
}

fn served() -> Result<Served, Box<dyn std::error::Error>> {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    sift(&kit.home, &["sync", "--wait", "words"])?;
    quiet(&kit.home)?;
    json(&sift(&kit.home, &["door", ANY_PORT])?)?;
    let granted = json(&sift(&kit.home, &["token", "add", "reader", "--collection", "notes"])?)?;
    let token = at(&granted, "/token").as_str().ok_or("token")?.to_owned();
    Ok(Served { serving: serve(&kit.home)?, token, kit })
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
fn a_door_that_is_closed_while_its_engine_runs_stays_open_until_the_engine_ends_and_the_command_says_so() -> Tested {
    let Served { serving, token, kit } = served()?;
    let asked = || request(&serving.network, "/v1/collections", Some(&token), "{}").map(|answer| answer.status);
    let moved = json(&sift(&kit.home, &["door", ANY_PORT])?)?;
    let stop = format!("{} stop", led(&kit.home));
    let why = "the engine that runs opens no other door before it ends: stop it, and the next one opens this door";
    assert_eq!((at(&moved, "/next"), at(&moved, "/note")), (json!(stop), json!(why)));
    let off = json(&sift(&kit.home, &["door", "--off"])?)?;
    let open = "the engine that runs keeps its door open until it ends";
    assert_eq!([at(&off, "/listen"), at(&off, "/next"), at(&off, "/note")], [json!(null), json!(stop), json!(open)]);
    assert_eq!(asked()?, 200);
    quiet(&kit.home)?;
    assert_eq!(asked().ok(), None);
    let again = json(&sift(&kit.home, &["door", "--off"])?)?;
    assert_eq!([at(&again, "/next"), at(&again, "/note")], [json!(null), json!(null)]);
    Ok(())
}

#[test]
fn a_collection_that_was_never_synced_leaves_no_store_to_erase_though_an_engine_runs() -> Tested {
    let Served { serving: _serving, kit, .. } = served()?;
    json(&sift(&kit.home, &["add", "far", "--remote", "sift.example:7461", "--token", "t"])?)?;
    let removed = json(&sift(&kit.home, &["remove", "far"])?)?;
    assert_eq!(at(&removed, "/store_erased"), json!("there was none: the collection was never synced here"));
    Ok(())
}

#[test]
fn a_second_home_searches_and_reads_through_the_served_homes_network_door() -> Tested {
    let Served { serving, token, kit: _kit } = served()?;
    let address = &serving.network;
    let other = tempfile::tempdir()?;
    let home = other.path().join("home");
    let added = sift(&home, &["add", "papers", "--remote", address, "--token", &token, "--as", "notes"])?;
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
    let Served { serving, token: secret, kit } = served()?;
    let address = &serving.network;
    assert_eq!(request(address, "/v1/collections", Some(&secret), "{}")?.status, 200);
    let withdrawn = json(&sift(&kit.home, &["token", "withdraw", "reader"])?)?;
    assert_eq!(at(&withdrawn, "/withdrawn"), json!("reader"));
    let refused_call = request(address, "/v1/collections", Some(&secret), "{}")?;
    assert_eq!(refused_call.status, 401);
    assert!(refused_call.text().contains("token is missing or wrong"), "{}", refused_call.text());
    Ok(())
}

#[test]
fn a_wrong_token_is_refused_by_the_served_door() -> Tested {
    let Served { serving, kit: _kit, .. } = served()?;
    let address = &serving.network;
    let other = tempfile::tempdir()?;
    let home = other.path().join("home");
    sift(&home, &["add", "papers", "--remote", address, "--token", "wrong", "--as", "notes"])?;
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
    let Served { serving: _serving, kit, .. } = served()?;
    let output = sift(&kit.home, &["search", "willow"])?;
    let found = json(&output)?;
    assert!(hits(&found).iter().any(|at| at.contains("valley.md")), "{found}");
    let listed = json(&sift(&kit.home, &["collections"])?)?;
    assert_eq!(at(&listed, "/collections/0/name"), json!("notes"));
    let removed = json(&sift(&kit.home, &["remove", "notes"])?)?;
    assert_eq!(
        at(&removed, "/store_erased"),
        json!(format!(
            "not yet: the running engine holds the home; run `{} stop`, then delete {}, or add the name again",
            led(&kit.home),
            text(&kit.home.join("stores").join("notes"))
        ))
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
fn stop_takes_no_door_file_left_behind_for_an_engine_to_stop() -> Tested {
    let kit = sandbox()?;
    sift(&kit.home, &["add", "notes", &text(&kit.notes)])?;
    let left = Acceptor::start(drop)?;
    fs::write(kit.home.join("door.json"), json!({"address": left.address, "token": "t"}).to_string())?;
    let gone = json(&sift(&kit.home, &["stop"])?)?;
    assert!(at(&gone, "/why").as_str().is_some_and(|why| why.starts_with("no engine runs for")), "{gone}");
    fs::remove_file(kit.home.join("door.json"))?;
    Ok(())
}

#[test]
fn a_door_file_whose_port_another_homes_engine_has_by_now_leads_to_an_engine_of_this_home() -> Tested {
    let (kit, other) = (sandbox()?, sandbox()?);
    for (Sandbox { home, notes, .. }, name) in [(&kit, "notes"), (&other, "papers")] {
        sift(home, &["add", name, &text(notes)])?;
        json(&sift(home, &["sync", "--wait", "words"])?)?;
    }
    quiet(&kit.home)?;
    let killed = serve(&kit.home)?;
    killed.child.borrow_mut().kill()?;
    waited(|| killed.ended());
    let doors = [&kit, &other].map(|each| each.home.join("door.json"));
    let kept =
        |door: &Path| Ok::<serde_json::Value, Box<dyn std::error::Error>>(serde_json::from_slice(&fs::read(door)?)?);
    let (left, theirs) = (kept(&doors[0])?, kept(&doors[1])?);
    let pointed = json!({
        "address": at(&theirs, "/address"), "token": at(&left, "/token"), "mark": at(&left, "/mark")
    });
    fs::write(&doors[0], pointed.to_string())?;
    let found = |home: &Path| Ok::<_, Box<dyn std::error::Error>>(hits(&json(&sift(home, &["search", "amber"])?)?));
    assert_eq!(found(&kit.home)?, ["notes/harbor.md:1-3"]);
    assert_eq!(found(&other.home)?, ["papers/harbor.md:1-3"]);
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
        json!(format!(
            "not yet: the running engine holds the home; run `{} stop`, then delete {}, or add the name again",
            led(&kit.home),
            text(&kit.home.join("stores").join("notes"))
        ))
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

#[test]
fn a_call_whose_engine_cannot_start_says_why_at_once() -> Tested {
    let kit = sandbox()?;
    json(&sift(&kit.home, &["add", "notes", &text(&kit.notes)])?)?;
    let taken = TcpListener::bind(ANY_PORT)?;
    let address = taken.local_addr()?.to_string();
    json(&sift(&kit.home, &["door", &address])?)?;
    let (code, said) = refused(&sift(&kit.home, &["status"])?);
    let folder = kit.home.display();
    assert!(said.starts_with(&format!("sift: the engine of {folder} could not start: ")), "{said}");
    assert!(said.contains(&address) && said.contains("`sift door --off` closes the network door"), "{said}");
    assert_eq!((code, kit.home.join("unstarted.txt").exists()), (Some(1), true));
    drop(taken);
    assert_eq!(sift(&kit.home, &["status"])?.status.code(), Some(0));
    assert!(!kit.home.join("unstarted.txt").exists());
    sift(&kit.home, &["stop"])?;
    Ok(())
}

#[test]
fn an_engine_that_finds_another_one_or_that_a_person_starts_leaves_no_reason_in_the_home() -> Tested {
    let Served { kit, serving: _serving, .. } = served()?;
    let (code, said) = refused(&sift(&kit.home, &["serve", "--idle", "5"])?);
    assert_eq!((code, kit.home.join("unstarted.txt").exists()), (Some(1), false), "{said}");
    let other = sandbox()?;
    let taken = TcpListener::bind(ANY_PORT)?;
    json(&sift(&other.home, &["door", &taken.local_addr()?.to_string()])?)?;
    let (alone, why) = refused(&sift(&other.home, &["serve"])?);
    assert_eq!((alone, other.home.join("unstarted.txt").exists()), (Some(1), false), "{why}");
    let photos = other.root.join("photos");
    fs::create_dir_all(&photos)?;
    fs::write(photos.join("holiday.jpg"), b"x")?;
    let (strange, reason) = refused(&sift(&photos, &["serve", "--idle", "5"])?);
    assert_eq!((strange, photos.join("unstarted.txt").exists()), (Some(1), false), "{reason}");
    Ok(())
}

#[test]
fn a_reason_that_cannot_be_left_is_told_beside_the_one_that_kept_the_door_shut() -> Tested {
    let kit = sandbox()?;
    let taken = TcpListener::bind(ANY_PORT)?;
    let address = taken.local_addr()?.to_string();
    json(&sift(&kit.home, &["door", &address])?)?;
    fs::create_dir_all(kit.home.join("unstarted.txt").join("in the way"))?;
    let (code, said) = refused(&sift(&kit.home, &["serve", "--idle", "5"])?);
    assert_eq!(code, Some(1));
    let lines: Vec<&str> = said.lines().collect();
    assert!(lines.first().is_some_and(|line| line.contains("unstarted.txt")), "{said}");
    assert!(lines.get(1).is_some_and(|line| line.contains(&address)), "{said}");
    Ok(())
}

use std::fs;
use std::path::Path;
use std::process::Stdio;

use serde_json::{Value, json};
use sift_testkit::clock::until;

use crate::agent::Running;
use crate::rig::{
    NO_LISTENER, Sandbox, Tested, agent_of, at, binary, command, end_agent, json, refused, sandbox, set_package,
    set_section, sift, text,
};

const RELATIVE: &str = "near-agent";
const PARTIAL: &str = "SIFT4_AGENT is `near-agent`: name the agent's folder by its whole path, from the root";
const NO_AGENT: &str = "no agent runs for this folder";
const UNTRUSTED: &str = "the token is not the agent's: its own lies in the file agent.token of the agent's folder";

fn agent_started(kit: &Sandbox, folder: &Path) -> Result<Running, std::io::Error> {
    let mut agent = command(Some(&kit.home), &["agent", "--folder", &text(folder)]);
    agent.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let running = Running(agent.spawn()?, folder.to_path_buf());
    until(|| folder.join("agent.door").is_file());
    Ok(running)
}

fn ended(folder: &Path) -> Result<String, Box<dyn std::error::Error>> {
    let output = end_agent(folder)?;
    assert_eq!(output.status.code(), Some(0), "{}", String::from_utf8_lossy(&output.stderr));
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}

fn stale_door(folder: &Path) -> Result<String, std::io::Error> {
    let door = format!("{NO_LISTENER}\nstale-token\n");
    fs::create_dir_all(folder)?;
    fs::write(folder.join("agent.door"), &door)?;
    Ok(door)
}

fn status_with_a_model(kit: &Sandbox, agent_folder: Option<&str>) -> Result<Value, Box<dyn std::error::Error>> {
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.toml"), "[model]\npackage = 'nowhere'\n")?;
    let mut status = command(Some(&kit.home), &["status"]);
    if let Some(folder) = agent_folder {
        status.env("SIFT4_AGENT", folder).current_dir(&kit.root);
    }
    json(&status.output()?)
}

#[test]
fn ending_an_agent_with_a_token_it_does_not_have_is_refused_and_the_agent_goes_on() -> Tested {
    let kit = sandbox()?;
    let folder = kit.root.join("agent-ending");
    let mut running = agent_started(&kit, &folder)?;
    let door = fs::read_to_string(folder.join("agent.door"))?;
    let address = door.lines().next().ok_or("an address")?;
    fs::write(folder.join("agent.door"), format!("{address}\nwrong\n"))?;
    let (code, said) = refused(&end_agent(&folder)?);
    assert_eq!((code, said), (Some(1), format!("sift: the agent refused to end: {UNTRUSTED}")));
    assert_eq!(running.0.try_wait()?, None);
    Ok(())
}

#[test]
fn a_door_that_no_agent_holds_is_removed_and_no_agent_is_said_to_run() -> Tested {
    let kit = sandbox()?;
    let folder = kit.root.join("agent-ending");
    stale_door(&folder)?;
    assert_eq!(ended(&folder)?, NO_AGENT);
    assert!(!folder.join("agent.door").exists());
    Ok(())
}

#[test]
fn a_folder_whose_lock_cannot_be_taken_is_named_and_its_door_stays() -> Tested {
    let kit = sandbox()?;
    let folder = kit.root.join("agent-ending");
    let door = stale_door(&folder)?;
    fs::create_dir(folder.join("LOCK"))?;
    let (code, said) = refused(&end_agent(&folder)?);
    assert_eq!(code, Some(1));
    assert!(said.contains(&text(&folder.join("LOCK"))), "{said}");
    assert_eq!(fs::read_to_string(folder.join("agent.door"))?, door);
    Ok(())
}

#[test]
fn a_call_that_finds_a_door_no_agent_holds_removes_it_and_starts_a_new_agent() -> Tested {
    let kit = sandbox()?;
    let stale = stale_door(&agent_of(&kit.home))?;
    let status = status_with_a_model(&kit, None)?;
    assert_eq!((at(&status, "/agents/0/agent"), at(&status, "/agents/0/fault")), (json!("this machine"), Value::Null));
    let door = fs::read_to_string(agent_of(&kit.home).join("agent.door"))?;
    assert_ne!(door, stale);
    Ok(())
}

#[test]
fn drafts_that_a_killed_agent_left_behind_do_not_stop_the_next_one() -> Tested {
    let kit = sandbox()?;
    let folder = kit.root.join("agent-ending");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("agent.door.new"), "half")?;
    fs::write(folder.join("agent.token.new"), "half")?;
    let _running = agent_started(&kit, &folder)?;
    let token = fs::read_to_string(folder.join("agent.token"))?;
    assert_eq!(token.trim().len(), 48, "{token}");
    Ok(())
}

fn assert_no_folder_was_made(kit: &Sandbox) {
    let places = [kit.root.join(RELATIVE), binary().with_file_name(RELATIVE)];
    assert_eq!(places.map(|folder| folder.exists()), [false, false]);
}

#[test]
fn an_agent_folder_that_is_no_whole_path_is_refused_by_the_agent_and_makes_no_folder() -> Tested {
    let kit = sandbox()?;
    for arguments in [["agent", "--end"].as_slice(), &["agent"]] {
        let mut agent = command(None, arguments);
        let output = agent.env("SIFT4_AGENT", RELATIVE).current_dir(&kit.root).output()?;
        assert_eq!(refused(&output), (Some(1), format!("sift: {PARTIAL}")), "{arguments:?}");
    }
    assert_no_folder_was_made(&kit);
    Ok(())
}

#[test]
fn an_engine_told_an_agent_folder_that_is_no_whole_path_says_so_under_its_own_agent() -> Tested {
    let kit = sandbox()?;
    let status = status_with_a_model(&kit, Some(RELATIVE))?;
    assert_eq!(
        (at(&status, "/agents/0/agent"), at(&status, "/agents/0/fault")),
        (json!("this machine"), json!(PARTIAL))
    );
    assert_no_folder_was_made(&kit);
    Ok(())
}

#[test]
fn a_folder_for_the_models_files_that_is_no_whole_path_is_refused_by_the_agent_and_told_by_the_engine() -> Tested {
    let kit = sandbox()?;
    set_section(&kit.home, "agent", &format!("packages = '{RELATIVE}'"))?;
    let said = "`agent.packages` in sift.toml is `near-agent`: name the folder of the models' files by its whole path, \
                from the root";
    let own = agent_of(&kit.home);
    let output = command(Some(&kit.home), &["agent"]).env("SIFT4_AGENT", &own).output()?;
    let (code, told) = refused(&output);
    assert_eq!((code, told.lines().last()), (Some(1), Some(format!("sift: {said}").as_str())));
    set_package(&kit.home, "model", "nowhere")?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    let unstarted = format!("sift's agent could not be started: {said}");
    assert_eq!(at(&status, "/agents/0/fault"), json!(unstarted), "{status}");
    Ok(())
}

#[test]
fn an_agent_that_cannot_read_its_records_of_checked_packages_says_so_and_goes_on() -> Tested {
    let kit = sandbox()?;
    let folder = kit.root.join("agent-ending");
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("checks"), "a file where the folder should be")?;
    let said = kit.root.join("said.txt");
    let mut agent = command(Some(&kit.home), &["agent", "--folder", &text(&folder)]);
    agent.stdin(Stdio::null()).stdout(Stdio::null()).stderr(fs::File::create(&said)?);
    let mut running = Running(agent.spawn()?, folder.clone());
    let trouble =
        format!("the records of checked packages could not be kept in order at {}: ", folder.join("checks").display());
    until(|| fs::read_to_string(&said).is_ok_and(|said| said.contains(&trouble)));
    assert_eq!(running.0.try_wait()?, None);
    Ok(())
}

#[test]
fn an_agent_starts_though_the_folder_it_is_to_keep_the_models_files_in_is_not_there_yet() -> Tested {
    let kit = sandbox()?;
    let absent = kit.root.join("models-to-be");
    set_section(&kit.home, "agent", &format!("packages = '{}'", text(&absent)))?;
    let own = agent_of(&kit.home);
    let mut agent = command(Some(&kit.home), &["agent"]);
    agent.env("SIFT4_AGENT", &own).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut running = Running(agent.spawn()?, own.clone());
    until(|| own.join("agent.door").is_file());
    assert_eq!(running.0.try_wait()?, None);
    Ok(())
}

use std::fs;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use serde_json::json;
use sift_engine::fault::Fault;
use sift_model::libraries::ModelRoute;
use sift_model::supplied::folders;
use sift_store::disk::Disk;
use sift_store::files::Files;
use sift_store::lock::Lock;
use sift_testkit::clock::{Still, until};
use sift_testkit::homes;

use crate::agent::{
    Running, agent_in, assert_listens, assert_says_where_it_listens, listening, listening_with, papers, run_agent,
};
use crate::meaning::modelled;
use crate::rig::{
    NO_LISTENER, Sandbox, Tested, agent_of, at, command, end_agent, json as json_of, refused, sandbox, set_package,
    sift, text,
};

fn own_fault(kit: &Sandbox) -> Result<String, Box<dyn std::error::Error>> {
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.toml"), "[model]\npackage = 'nowhere'\n")?;
    let status = crate::rig::json(&command(Some(&kit.home), &["status"]).output()?)?;
    assert_eq!(at(&status, "/agents/0/agent"), json!("this machine"), "{status}");
    let fault = at(&status, "/agents/0/fault");
    Ok(fault.as_str().ok_or("a fault")?.to_owned())
}

fn door_of(folder: &Path, address: &str) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    fs::write(folder.join("agent.door"), format!("{address}\na-token\n"))
}

#[test]
fn an_engine_whose_agents_folder_cannot_be_locked_says_what_stopped_it() -> Tested {
    let kit = sandbox()?;
    let folder = agent_of(&kit.home);
    door_of(&folder, NO_LISTENER)?;
    fs::create_dir(folder.join("LOCK"))?;
    let (_, ending) = refused(&end_agent(&folder)?);
    let fault = own_fault(&kit)?;
    fs::remove_file(folder.join("agent.door"))?;
    assert_eq!(format!("sift: {fault}"), ending);
    Ok(())
}

#[test]
fn an_engine_whose_agents_door_names_no_address_says_that_the_agent_cannot_be_reached() -> Tested {
    let kit = sandbox()?;
    let folder = agent_of(&kit.home);
    door_of(&folder, "nowhere")?;
    let held = Lock::hold(&folder)?;
    let fault = own_fault(&kit)?;
    fs::remove_file(folder.join("agent.door"))?;
    drop(held);
    assert_eq!(fault, "the agent nowhere that runs the models could not be reached: invalid socket address");
    Ok(())
}

#[test]
fn an_engine_that_finds_no_agent_behind_the_door_and_cannot_start_one_says_why() -> Tested {
    let kit = sandbox()?;
    let folder = agent_of(&kit.home);
    door_of(&folder, NO_LISTENER)?;
    let held = Lock::hold(&folder)?;
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("runtimes"), "a file where the runtimes lie")?;
    let fault = own_fault(&kit)?;
    fs::remove_file(folder.join("agent.door"))?;
    drop(held);
    assert!(fault.starts_with("sift's agent could not be started: "), "{fault}");
    assert!(fault.contains(&text(&kit.home.join("runtimes"))), "{fault}");
    Ok(())
}

#[test]
fn an_agent_told_to_listen_where_another_already_listens_says_so_and_announces_no_door() -> Tested {
    let kit = sandbox()?;
    let taken = TcpListener::bind("127.0.0.1:0")?;
    let address = taken.local_addr()?.to_string();
    let why = TcpListener::bind(&address).err().ok_or("a port in use")?;
    let [certificate, key] = papers(&kit)?;
    let more = ["--listen", &address, "--certificate", &certificate, "--key", &key];
    let said = refused(&run_agent(&kit, &more).output()?);
    assert_eq!(said, (Some(1), format!("sift: the agent cannot listen at {address}: {why}")));
    assert!(!agent_in(&kit).join("agent.door").exists());
    Ok(())
}

#[test]
fn a_door_that_a_killed_agent_left_behind_does_not_hide_why_a_new_one_cannot_listen() -> Tested {
    let kit = sandbox()?;
    let folder = agent_in(&kit);
    fs::create_dir_all(&folder)?;
    fs::write(folder.join("agent.door"), "127.0.0.1:1\na-token\n192.0.2.1:7000\n")?;
    let taken = TcpListener::bind("127.0.0.1:0")?;
    let address = taken.local_addr()?.to_string();
    let why = TcpListener::bind(&address).err().ok_or("a port in use")?;
    let [certificate, key] = papers(&kit)?;
    let more = ["--listen", &address, "--certificate", &certificate, "--key", &key];
    let unbound = format!("sift: the agent cannot listen at {address}: {why}");
    assert_eq!(refused(&run_agent(&kit, &more).output()?), (Some(1), unbound));
    Ok(())
}

const UNREAD: &str = "sift: the settings of this machine's home could not be read, so the model workers look for ONNX \
                      Runtime beside the program, and the models' files go into the agent's own folder: mend them and \
                      start the agent again: ";

fn broken_settings(kit: &Sandbox) -> std::io::Result<()> {
    fs::create_dir_all(&kit.home)?;
    fs::write(kit.home.join("sift.toml"), "not = [settings")
}

#[test]
fn an_agent_whose_users_home_cannot_be_read_says_so_in_one_line_and_runs_all_the_same() -> Tested {
    let kit = sandbox()?;
    broken_settings(&kit)?;
    let mut agent = listening(&kit, "127.0.0.1:0")?;
    let said = agent.said.next().ok_or("a line")??;
    let why = said.strip_prefix(UNREAD).ok_or_else(|| said.clone())?;
    assert!(why.contains("sift.toml"), "{why}");
    assert_says_where_it_listens(&kit, &mut agent)?;
    Ok(())
}

fn folder_in(kit: &Sandbox, name: &str) -> std::io::Result<String> {
    let folder = kit.root.join(name);
    fs::create_dir_all(&folder)?;
    Ok(text(&folder))
}

fn supplied_in(kit: &Sandbox, route: ModelRoute) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let runtimes = kit.home.join("runtimes");
    fs::create_dir_all(&runtimes)?;
    Ok(runtimes.join(folders(route).first().ok_or("a supplied folder")?))
}

#[test]
fn an_agent_that_was_given_a_runtime_and_libraries_still_says_that_the_users_settings_cannot_be_read() -> Tested {
    let kit = sandbox()?;
    broken_settings(&kit)?;
    let (runtime, libraries) = (folder_in(&kit, "a-runtime")?, folder_in(&kit, "some-libraries")?);
    let mut agent = listening_with(&kit, "127.0.0.1:0", &["--runtime", &runtime, "--libraries", &libraries])?;
    let said = agent.said.next().ok_or("a line")??;
    assert!(said.starts_with(UNREAD), "{said}");
    assert_listens(&kit, &mut agent)?;
    Ok(())
}

#[test]
fn an_agent_that_was_given_only_a_runtime_still_looks_into_the_users_home_for_libraries() -> Tested {
    let kit = sandbox()?;
    broken_settings(&kit)?;
    let runtime = folder_in(&kit, "a-runtime")?;
    let mut agent = listening_with(&kit, "127.0.0.1:0", &["--runtime", &runtime])?;
    let said = agent.said.next().ok_or("a line")??;
    assert!(said.starts_with(UNREAD), "{said}");
    assert_listens(&kit, &mut agent)?;
    Ok(())
}

#[test]
fn an_agent_that_was_given_only_libraries_still_looks_into_the_users_home_for_a_runtime() -> Tested {
    let kit = sandbox()?;
    broken_settings(&kit)?;
    let libraries = folder_in(&kit, "some-libraries")?;
    let mut agent = listening_with(&kit, "127.0.0.1:0", &["--libraries", &libraries])?;
    let said = agent.said.next().ok_or("a line")??;
    assert!(said.starts_with(UNREAD), "{said}");
    assert_says_where_it_listens(&kit, &mut agent)?;
    Ok(())
}

#[test]
fn an_agent_that_was_given_only_libraries_takes_the_runtime_that_lies_in_the_users_home() -> Tested {
    let kit = sandbox()?;
    fs::create_dir(supplied_in(&kit, ModelRoute::Cpu)?)?;
    let libraries = folder_in(&kit, "some-libraries")?;
    let mut agent = listening_with(&kit, "127.0.0.1:0", &["--libraries", &libraries])?;
    assert_listens(&kit, &mut agent)?;
    Ok(())
}

#[test]
fn an_agent_that_was_given_only_a_runtime_takes_the_libraries_that_lie_in_the_users_home() -> Tested {
    let kit = sandbox()?;
    let libraries = supplied_in(&kit, ModelRoute::Rtx)?;
    fs::write(&libraries, "a file where the libraries lie")?;
    let why = Disk::from(Arc::new(Still::default())).list(&libraries).err().ok_or("a file")?;
    let runtime = folder_in(&kit, "a-runtime")?;
    let mut agent = listening_with(&kit, "127.0.0.1:0", &["--runtime", &runtime])?;
    assert_eq!(agent.said.next().ok_or("a line")??, format!("sift: {}", Fault::from(why)));
    Ok(())
}

#[test]
fn an_agent_started_by_hand_takes_the_runtime_from_the_users_home() -> Tested {
    let (kit, model) = modelled()?;
    let folder = text(&agent_of(&kit.home));
    let mut by_hand = command(Some(&kit.home), &["agent", "--folder", &folder]);
    homes::without_runtime(&mut by_hand).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let _running = Running(by_hand.spawn()?, agent_of(&kit.home));
    until(|| agent_of(&kit.home).join("agent.door").is_file());
    set_package(&kit.home, "model", &model)?;
    json_of(&sift(&kit.home, &["sync"])?)?;
    json_of(&sift(&kit.home, &["search", "amber"])?)?;
    let status = json_of(&sift(&kit.home, &["status"])?)?;
    let devices = at(&status, "/agents/0/devices").as_array().cloned().unwrap_or_default();
    let hosted = devices.iter().flat_map(|device| at(device, "/models").as_array().cloned().unwrap_or_default());
    assert_eq!(hosted.map(|one| at(&one, "/state")).collect::<Vec<_>>(), [json!("loaded")], "{status}");
    Ok(())
}

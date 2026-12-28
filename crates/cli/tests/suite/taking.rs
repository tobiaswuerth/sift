use std::fs;
use std::net::{TcpListener, TcpStream};
use std::process::Stdio;

use sift_proto::asks::EngineAsk;
use sift_proto::stream::receive;
use sift_store::lock::Lock;
use sift_testkit::clock::until;

use crate::agent::{Running, agent_in, assert_says_where_it_listens, listening, papers, run_agent};
use crate::rig::{Sandbox, Tested, agent_of, command, refused, sandbox, text};

const REPLACED: &str = "sift: the agent that ran for this folder did not listen for other machines: it was ended with \
                        every model it held, and this one takes its place";

fn runs(named: &str) -> String {
    format!("sift: an agent already runs for this folder: end it with `sift agent{named} --end`, then start this one")
}

fn assert_refused_beside(kit: &Sandbox, more: &[&str]) -> Tested {
    let said = refused(&run_agent(kit, more).output()?);
    let named = format!(" --folder \"{}\"", agent_in(kit).display());
    assert_eq!(said, (Some(1), runs(&named)), "{more:?}");
    Ok(())
}

fn quiet_agent(kit: &Sandbox) -> Result<Running, std::io::Error> {
    let mut agent = run_agent(kit, &[]);
    agent.stdout(Stdio::null()).stderr(Stdio::null());
    let running = Running(agent.spawn()?, agent_in(kit));
    until(|| agent_in(kit).join("agent.door").is_file());
    Ok(running)
}

#[test]
fn a_second_agent_for_a_folder_whose_agent_lives_is_refused_and_the_first_goes_on() -> Tested {
    let kit = sandbox()?;
    let mut first = quiet_agent(&kit)?;
    let door = fs::read_to_string(agent_in(&kit).join("agent.door"))?;
    assert_refused_beside(&kit, &[])?;
    assert_eq!(first.0.try_wait()?, None);
    assert_eq!(fs::read_to_string(agent_in(&kit).join("agent.door"))?, door);
    Ok(())
}

#[test]
fn an_agent_that_listens_is_not_taken_over_by_one_that_listens_or_one_that_does_not() -> Tested {
    let kit = sandbox()?;
    let mut first = listening(&kit, "127.0.0.1:0")?;
    assert_says_where_it_listens(&kit, &mut first)?;
    until(|| agent_in(&kit).join("agent.door").is_file());
    let [certificate, key] = papers(&kit)?;
    assert_refused_beside(&kit, &["--listen", "127.0.0.1:0", "--certificate", &certificate, "--key", &key])?;
    assert_refused_beside(&kit, &[])
}

#[test]
fn the_same_listening_command_run_twice_is_refused_as_a_second_agent_and_the_first_goes_on() -> Tested {
    let kit = sandbox()?;
    let mut first = listening(&kit, "127.0.0.1:0")?;
    let address = assert_says_where_it_listens(&kit, &mut first)?;
    until(|| agent_in(&kit).join("agent.door").is_file());
    let door = fs::read_to_string(agent_in(&kit).join("agent.door"))?;
    let [certificate, key] = papers(&kit)?;
    assert_refused_beside(&kit, &["--listen", &address, "--certificate", &certificate, "--key", &key])?;
    assert_eq!(first.running.0.try_wait()?, None);
    assert_eq!(fs::read_to_string(agent_in(&kit).join("agent.door"))?, door);
    Ok(())
}

#[test]
fn an_agent_told_to_listen_ends_the_one_that_listens_to_nobody_and_takes_its_place() -> Tested {
    let kit = sandbox()?;
    let mut old = quiet_agent(&kit)?;
    let mut new = listening(&kit, "127.0.0.1:0")?;
    assert_eq!(new.said.next().ok_or("a line")??, REPLACED);
    let address = assert_says_where_it_listens(&kit, &mut new)?;
    until(|| agent_in(&kit).join("agent.door").is_file());
    let door = fs::read_to_string(agent_in(&kit).join("agent.door"))?;
    assert_eq!(door.lines().nth(2), Some(address.as_str()), "{door}");
    assert_eq!(old.0.wait()?.code(), Some(0));
    assert_refused_beside(&kit, &[])
}

#[test]
fn an_agent_that_takes_over_waits_until_the_old_one_lets_go_of_the_folder() -> Tested {
    let kit = sandbox()?;
    let folder = agent_in(&kit);
    fs::create_dir_all(&folder)?;
    let held = Lock::hold(&folder)?;
    let old = TcpListener::bind("127.0.0.1:0")?;
    let door = folder.join("agent.door");
    fs::write(&door, format!("{}\nold-token\n", old.local_addr()?))?;
    let withdrawn = door.clone();
    let leaving = std::thread::spawn(move || -> std::io::Result<Option<EngineAsk>> {
        let (mut stream, _) = old.accept()?;
        let asked = receive::<EngineAsk>(&mut stream).map_err(std::io::Error::other)?;
        fs::remove_file(withdrawn)?;
        Ok(asked)
    });
    let mut new = listening(&kit, "127.0.0.1:0")?;
    assert_eq!(new.said.next().ok_or("a line")??, REPLACED);
    let asked = leaving.join().map_err(|_lost| "the old agent")??;
    assert_eq!(asked, Some(EngineAsk::Close { token: "old-token".to_owned() }));
    drop(held);
    let address = assert_says_where_it_listens(&kit, &mut new)?;
    until(|| door.is_file());
    assert_eq!(fs::read_to_string(&door)?.lines().nth(2), Some(address.as_str()));
    Ok(())
}

#[test]
fn an_agent_for_the_folder_of_sifts_own_is_refused_without_naming_a_folder() -> Tested {
    let kit = sandbox()?;
    let folder = agent_of(&kit.home);
    let mut first = command(Some(&kit.home), &["agent"]);
    first.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let _first = Running(first.spawn()?, folder.clone());
    until(|| folder.join("agent.door").is_file());
    let said = refused(&command(Some(&kit.home), &["agent"]).output()?);
    assert_eq!(said, (Some(1), runs("")));
    Ok(())
}

#[test]
fn an_agent_that_finds_the_folder_held_and_no_door_waits_and_takes_the_folder_once_it_is_free() -> Tested {
    let kit = sandbox()?;
    let folder = agent_in(&kit);
    fs::create_dir_all(&folder)?;
    let held = Lock::hold(&folder)?;
    let address = TcpListener::bind("127.0.0.1:0")?.local_addr()?.to_string();
    let mut waiting = listening(&kit, &address)?;
    until(|| TcpStream::connect(&address).is_ok());
    let shown = command(None, &["--version"]).output()?;
    assert_eq!(shown.status.code(), Some(0));
    drop(held);
    assert_eq!(assert_says_where_it_listens(&kit, &mut waiting)?, address);
    Ok(())
}

#[test]
fn an_agent_that_cannot_listen_or_has_no_certificate_leaves_the_living_agent_alone() -> Tested {
    let kit = sandbox()?;
    let mut first = quiet_agent(&kit)?;
    let door = fs::read_to_string(agent_in(&kit).join("agent.door"))?;
    let [certificate, key] = papers(&kit)?;
    let taken = TcpListener::bind("127.0.0.1:0")?;
    let address = taken.local_addr()?.to_string();
    let why = TcpListener::bind(&address).err().ok_or("a port in use")?;
    let more = ["--listen", &address, "--certificate", &certificate, "--key", &key];
    let unbound = format!("sift: the agent cannot listen at {address}: {why}");
    assert_eq!(refused(&run_agent(&kit, &more).output()?), (Some(1), unbound));
    let empty = kit.root.join("empty.pem");
    fs::write(&empty, "no certificate")?;
    let uncertified = ["--listen", "127.0.0.1:0", "--certificate", &text(&empty), "--key", &key];
    let (code, said) = refused(&run_agent(&kit, &uncertified).output()?);
    assert_eq!(code, Some(1));
    assert!(said.contains("empty.pem") && said.contains("holds no certificate"), "{said}");
    assert_eq!(first.0.try_wait()?, None);
    assert_eq!(fs::read_to_string(agent_in(&kit).join("agent.door"))?, door);
    Ok(())
}

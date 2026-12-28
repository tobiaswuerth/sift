use std::cell::RefCell;
use std::fs;
use std::io::{BufRead, BufReader, Lines, Read};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, ChildStderr, Command, Stdio};

use serde_json::{Value, json};
use sift_testkit::clock::until;
use sift_testkit::vouched::papers_in;

use crate::meaning::modelled;
use crate::rig::{Sandbox, Tested, agent_of, at, command, end_agent, json, refused, sandbox, sift, text};
use crate::setup::lines;

const NO_RUNTIME: &str = "sift: no folder of ONNX Runtime is known on this machine: the model workers look for it \
                          beside the program, and where it is not there no model loads; `sift setup` on this machine \
                          fetches it: end this agent with `sift agent --end` after it and start it again, or name the \
                          folder with --runtime";
const NO_FOLDER: &str = "sift: no folder for sift's agent is known: set SIFT4_AGENT";

pub(crate) struct Running(pub(crate) Child, pub(crate) PathBuf);

impl Drop for Running {
    fn drop(&mut self) {
        let ended = end_agent(&self.1).is_ok_and(|output| output.stdout.starts_with(b"the agent ended"));
        if !ended {
            self.0.kill().ok();
        }
        self.0.wait().ok();
        fs::remove_file(self.1.join("agent.door")).ok();
    }
}

pub(crate) struct Listening {
    pub(crate) running: Running,
    pub(crate) said: Lines<BufReader<ChildStderr>>,
}

pub(crate) fn agent_in(kit: &Sandbox) -> PathBuf {
    kit.root.join("agent-by-hand")
}

pub(crate) fn run_agent(kit: &Sandbox, more: &[&str]) -> Command {
    let folder = text(&agent_in(kit));
    let mut agent = command(Some(&kit.home), &["agent", "--folder", &folder]);
    agent.args(more).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    agent
}

pub(crate) fn papers(kit: &Sandbox) -> Result<[String; 2], std::io::Error> {
    let files = papers_in(&kit.root)?;
    Ok([text(&files.certificate), text(&files.key)])
}

pub(crate) fn listening(kit: &Sandbox, address: &str) -> Result<Listening, Box<dyn std::error::Error>> {
    listening_with(kit, address, &[])
}

pub(crate) fn listening_with(
    kit: &Sandbox,
    address: &str,
    extra: &[&str],
) -> Result<Listening, Box<dyn std::error::Error>> {
    let [certificate, key] = papers(kit)?;
    let mut more = vec!["--listen", address, "--certificate", &certificate, "--key", &key];
    more.extend_from_slice(extra);
    let mut running = Running(run_agent(kit, &more).spawn()?, agent_in(kit));
    let said = BufReader::new(running.0.stderr.take().ok_or("the errors")?).lines();
    Ok(Listening { running, said })
}

pub(crate) fn assert_says_where_it_listens(
    kit: &Sandbox,
    listening: &mut Listening,
) -> Result<String, Box<dyn std::error::Error>> {
    assert_eq!(listening.said.next().ok_or("a line")??, NO_RUNTIME);
    assert_listens(kit, listening)
}

pub(crate) fn assert_listens(kit: &Sandbox, listening: &mut Listening) -> Result<String, Box<dyn std::error::Error>> {
    let line = listening.said.next().ok_or("a line")??;
    let address = line
        .split_once("listens at ")
        .and_then(|(_, rest)| rest.split_once(": on another"))
        .map(|(address, _)| address.to_owned())
        .ok_or("an address")?;
    let port = address.strip_prefix("127.0.0.1:").ok_or("the loopback")?.parse::<u16>()?;
    assert_ne!(port, 0, "{line}");
    let token = agent_in(kit).join("agent.token");
    let said = format!(
        "sift: the agent listens at {address}: on another machine `sift setup --agent TOKEN@HOST:{port} --certificate \
         FILE` names it, with this machine's name as HOST, its certificate as FILE and the token that lies in {}",
        token.display()
    );
    assert_eq!(line, said);
    Ok(address)
}

#[test]
fn an_agent_that_listens_says_where_and_with_which_token_and_keeps_that_token_for_the_next_start() -> Tested {
    let kit = sandbox()?;
    let token = agent_in(&kit).join("agent.token");
    let mut first = listening(&kit, "127.0.0.1:0")?;
    assert_says_where_it_listens(&kit, &mut first)?;
    let kept = fs::read_to_string(&token)?;
    assert_eq!(kept.trim().len(), 48, "{kept}");
    drop(first);
    let mut again = listening(&kit, "127.0.0.1:0")?;
    assert_says_where_it_listens(&kit, &mut again)?;
    assert_eq!(fs::read_to_string(&token)?, kept);
    Ok(())
}

#[test]
fn a_token_that_was_written_by_hand_is_used_and_left_as_it_is() -> Tested {
    let kit = sandbox()?;
    let token = agent_in(&kit).join("agent.token");
    fs::create_dir_all(agent_in(&kit))?;
    fs::write(&token, "a-token-of-the-test\n")?;
    let mut agent = listening(&kit, "127.0.0.1:0")?;
    assert_says_where_it_listens(&kit, &mut agent)?;
    until(|| agent_in(&kit).join("agent.door").is_file());
    let door = fs::read_to_string(agent_in(&kit).join("agent.door"))?;
    assert_eq!(door.lines().nth(1), Some("a-token-of-the-test"), "{door}");
    assert_eq!(fs::read_to_string(&token)?, "a-token-of-the-test\n");
    Ok(())
}

#[test]
fn an_engine_of_another_home_sees_the_devices_of_an_agent_that_listens_with_its_token() -> Tested {
    let kit = sandbox()?;
    let mut agent = listening(&kit, "127.0.0.1:0")?;
    let address = assert_says_where_it_listens(&kit, &mut agent)?;
    until(|| agent_in(&kit).join("agent.door").is_file());
    let token = fs::read_to_string(agent_in(&kit).join("agent.token"))?;
    let [certificate, _] = papers(&kit)?;
    fs::create_dir_all(&kit.home)?;
    let settings = format!(
        "[model]\npackage = 'nowhere'\n[agent]\naddress = \"{}@{address}\"\ncertificate = '{certificate}'\n",
        token.trim()
    );
    fs::write(kit.home.join("sift.toml"), settings)?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/agents/1/agent"), json!(address));
    assert_eq!(at(&status, "/agents/1/fault"), json!(null), "{status}");
    let devices = at(&status, "/agents/1/devices").as_array().cloned().unwrap_or_default();
    let processors: Vec<_> = devices.iter().filter(|device| at(device, "/device") == json!("the processor")).collect();
    assert_eq!(processors.iter().map(|device| at(device, "/name")).collect::<Vec<_>>(), [json!("the processor")]);
    Ok(())
}

#[test]
fn a_status_names_an_agent_that_cannot_be_reached_and_why() -> Tested {
    let kit = sandbox()?;
    let [certificate, _] = papers(&kit)?;
    let closed = TcpListener::bind("127.0.0.1:0")?;
    let address = closed.local_addr()?.to_string();
    drop(closed);
    fs::create_dir_all(&kit.home)?;
    let settings =
        format!("[model]\npackage = 'nowhere'\n[agent]\naddress = \"tok@{address}\"\ncertificate = '{certificate}'\n");
    fs::write(kit.home.join("sift.toml"), settings)?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/agents/0/agent"), json!("this machine"));
    assert_eq!((at(&status, "/agents/1/agent"), at(&status, "/agents/1/devices")), (json!(address), json!([])));
    let fault = at(&status, "/agents/1/fault");
    let wanted = format!("the agent {address} that runs the models could not be reached: ");
    assert!(fault.as_str().is_some_and(|said| said.starts_with(&wanted)), "{fault}");
    Ok(())
}

#[test]
fn an_agent_is_told_to_listen_with_a_certificate_and_a_key_or_not_at_all() -> Tested {
    let kit = sandbox()?;
    let [certificate, key] = papers(&kit)?;
    for more in [
        ["--listen", "127.0.0.1:0"].as_slice(),
        &["--listen", "127.0.0.1:0", "--certificate", &certificate],
        &["--listen", "127.0.0.1:0", "--key", &key],
        &["--certificate", &certificate],
        &["--key", &key],
    ] {
        assert_eq!(run_agent(&kit, more).output()?.status.code(), Some(2), "{more:?}");
    }
    assert!(!agent_in(&kit).exists());
    Ok(())
}

#[test]
fn an_agent_with_a_certificate_that_holds_none_is_refused_and_announces_no_door() -> Tested {
    let kit = sandbox()?;
    let [_, key] = papers(&kit)?;
    let empty = kit.root.join("empty.pem");
    fs::write(&empty, "no certificate")?;
    let more = ["--listen", "127.0.0.1:0", "--certificate", &text(&empty), "--key", &key];
    let (code, said) = refused(&run_agent(&kit, &more).output()?);
    assert_eq!(code, Some(1));
    assert!(said.contains("empty.pem") && said.contains("holds no certificate"), "{said}");
    assert!(!agent_in(&kit).join("agent.door").exists());
    Ok(())
}

#[test]
fn an_agent_whose_token_cannot_be_read_says_so_and_announces_no_door() -> Tested {
    let kit = sandbox()?;
    fs::create_dir_all(agent_in(&kit).join("agent.token"))?;
    let (code, said) = refused(&run_agent(&kit, &[]).output()?);
    assert_eq!(code, Some(1));
    assert!(said.starts_with("sift: ") && said.contains("agent.token"), "{said}");
    assert!(!agent_in(&kit).join("agent.door").exists());
    Ok(())
}

#[test]
fn an_agent_without_a_folder_of_the_user_asks_for_one() -> Tested {
    let kit = sandbox()?;
    let output = command(None, &["--home", &text(&kit.home), "agent"]).output()?;
    assert_eq!(refused(&output), (Some(1), NO_FOLDER.to_owned()));
    Ok(())
}

#[test]
fn an_agent_needs_no_home_of_sift_for_it_holds_no_data_of_its_own() -> Tested {
    let kit = sandbox()?;
    let folder = text(&agent_in(&kit));
    let mut agent = command(None, &["agent", "--folder", &folder]);
    agent.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let running = RefCell::new(Running(agent.spawn()?, agent_in(&kit)));
    let door = agent_in(&kit).join("agent.door");
    until(|| door.is_file() || matches!(running.borrow_mut().0.try_wait(), Ok(Some(_))));
    let mut said = String::new();
    if !door.is_file() {
        std::io::Read::read_to_string(&mut running.borrow_mut().0.stderr.take().ok_or("the errors")?, &mut said)?;
    }
    assert!(door.is_file(), "{said}");
    Ok(())
}

#[test]
fn ending_where_no_agent_runs_says_so() -> Tested {
    let kit = sandbox()?;
    let folder = agent_in(&kit);
    let output = end_agent(&folder)?;
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!((output.status.code(), said.trim()), (Some(0), "no agent runs for this folder"));
    Ok(())
}

#[test]
fn an_agent_that_runs_is_ended_with_its_door_and_then_none_runs() -> Tested {
    let kit = sandbox()?;
    let folder = agent_in(&kit);
    let running = RefCell::new(Running(run_agent(&kit, &[]).spawn()?, agent_in(&kit)));
    until(|| folder.join("agent.door").is_file());
    let output = end_agent(&folder)?;
    let said = String::from_utf8_lossy(&output.stdout).into_owned();
    assert_eq!(
        (output.status.code(), said.trim()),
        (Some(0), "the agent ended: it held no model and no engine was joined")
    );
    assert!(!folder.join("agent.door").exists());
    until(|| matches!(running.borrow_mut().0.try_wait(), Ok(Some(_))));
    assert_eq!(running.borrow_mut().0.wait()?.code(), Some(0));
    let after = end_agent(&folder)?;
    assert_eq!(String::from_utf8_lossy(&after.stdout).trim(), "no agent runs for this folder");
    Ok(())
}

#[test]
fn ending_takes_no_flag_of_an_agent_that_is_to_run() -> Tested {
    let kit = sandbox()?;
    for more in [
        ["--end", "--runtime", "r"],
        ["--end", "--libraries", "l"],
        ["--end", "--packages", "p"],
        ["--end", "--listen", "127.0.0.1:0"],
    ] {
        assert_eq!(run_agent(&kit, &more).output()?.status.code(), Some(2), "{more:?}");
    }
    assert!(!agent_in(&kit).exists());
    Ok(())
}

#[test]
fn an_agent_that_holds_a_model_is_ended_together_with_its_worker() -> Tested {
    let (kit, model) = modelled()?;
    let folder = text(&agent_of(&kit.home));
    let library = sift_testkit::runtime::library().ok_or("ORT_DYLIB_PATH names no runtime")?;
    let runtime = text(library.parent().ok_or("a folder")?);
    let mut by_hand = command(Some(&kit.home), &["agent", "--folder", &folder, "--runtime", &runtime]);
    by_hand.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut running = Running(by_hand.spawn()?, agent_of(&kit.home));
    until(|| agent_of(&kit.home).join("agent.door").is_file());
    json(&sift(&kit.home, &["model", &model])?)?;
    json(&sift(&kit.home, &["sync", "--wait", "meaning"])?)?;
    json(&sift(&kit.home, &["search", "amber"])?)?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    let devices = at(&status, "/agents/0/devices").as_array().cloned().unwrap_or_default();
    let hosted = devices.iter().flat_map(|device| at(device, "/models").as_array().cloned().unwrap_or_default());
    let hosted: Vec<_> = hosted.collect();
    let [one] = hosted.as_slice() else { return Err(format!("not one model lies loaded: {status}").into()) };
    assert_eq!(at(one, "/state"), json!("loaded"), "{status}");
    let holds = |device: &&Value| at(device, "/models/0/state") == json!("loaded");
    let device = devices.iter().find(holds).map(|device| at(device, "/device")).ok_or("the device that holds it")?;
    let words = |value: Value| value.as_str().map(str::to_owned).ok_or("a text");
    let (package, device) = (words(at(one, "/model"))?, words(device)?);
    let ended = end_agent(&agent_of(&kit.home))?;
    let told = format!("the agent ended: it held the model {package} on {device}; an engine was joined");
    assert_eq!((String::from_utf8_lossy(&ended.stdout).trim(), ended.status.code()), (told.as_str(), Some(0)));
    let mut said = String::new();
    running.0.stderr.take().ok_or("the errors")?.read_to_string(&mut said)?;
    assert_eq!(running.0.wait()?.code(), Some(0), "{said}");
    Ok(())
}

#[test]
fn an_agent_that_refuses_the_token_fails_the_setup_with_its_reason_and_the_status_says_so() -> Tested {
    let (kit, model) = modelled()?;
    let mut far = listening(&kit, "127.0.0.1:0")?;
    let address = assert_listens(&kit, &mut far)?;
    until(|| agent_in(&kit).join("agent.door").is_file());
    let [certificate, _] = papers(&kit)?;
    json(&sift(&kit.home, &["model", &model])?)?;
    let settings = fs::read_to_string(kit.home.join("sift.toml"))?;
    fs::write(kit.home.join("sift.toml"), format!("{settings}\n[ranker]\npackage = \"none\"\n"))?;
    let wrong = format!("wrong@{address}");
    let set = sift(&kit.home, &["setup", "--agent", &wrong, "--certificate", &certificate])?;
    let told = lines(&set)?;
    let start = told.iter().find(|line| at(line, "/step") == json!("start")).ok_or("the start")?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    let fault = at(&status, "/agents/1/fault").as_str().ok_or("a fault")?.to_owned();
    assert_eq!(at(&status, "/agents/1/refused"), json!(true), "{status}");
    assert_eq!(fault, "the token is not the agent's: its own lies in the file agent.token of the agent's folder");
    let why = format!("the agent at {address} cannot be joined: {fault}");
    assert_eq!((at(start, "/state"), at(start, "/why")), (json!("failed"), json!(why)), "{told:?}");
    assert_eq!(set.status.code(), Some(1));
    Ok(())
}

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use sift_testkit::clock::until;
use sift_testkit::dated::age;
use sift_testkit::vouched::papers_in;

use crate::agent::Running;
use crate::meaning::modelled;
use crate::rig::{Sandbox, Tested, agent_of, at, command, json, set_package, set_section, sift, text};

const UNLOADABLE: &str = "meaning: the model cannot be loaded on any device of this agent: the package file `graphs.cpu` \
                          cannot be used, as it holds no graph on this machine, which keeps only what the engine reads of \
                          the model: build the package again with the packer";

struct FarMachine {
    kit: Sandbox,
    packages: PathBuf,
    named: PathBuf,
}

fn copied(from: &Path, to: &Path, only: &[&str]) -> Result<(), std::io::Error> {
    fs::create_dir_all(to)?;
    for held in fs::read_dir(from)? {
        let path = held?.path();
        let Some(name) = path.file_name() else { continue };
        if path.is_dir() {
            copied(&path, &to.join(name), only)?;
        } else if only.is_empty() || only.iter().any(|wanted| name == *wanted) {
            fs::copy(&path, to.join(name))?;
        }
    }
    Ok(())
}

fn far_machine() -> Result<FarMachine, Box<dyn std::error::Error>> {
    let (kit, model) = modelled()?;
    let model = PathBuf::from(model);
    let hash = model.file_name().ok_or("a package folder")?;
    let (packages, named) = (kit.root.join("packages"), kit.root.join("words").join(hash));
    copied(&model, &packages.join(hash), &[])?;
    copied(&model, &named, &["package.json", "tokenizer.json"])?;
    fs::remove_dir_all(&model)?;
    let settings = fs::read_to_string(kit.home.join("sift.toml"))?;
    let package = format!("[model]\npackage = '{}'\n", named.display());
    fs::write(kit.home.join("sift.toml"), format!("{settings}\n{package}"))?;
    Ok(FarMachine { kit, packages, named })
}

fn started(machine: &FarMachine, packages: Option<&Path>) -> Result<Running, Box<dyn std::error::Error>> {
    let folder = text(&agent_of(&machine.kit.home));
    let library = sift_testkit::runtime::library().ok_or("ORT_DYLIB_PATH names no runtime")?;
    let runtime = text(library.parent().ok_or("a folder")?);
    let mut agent = command(Some(&machine.kit.home), &["agent", "--folder", &folder, "--runtime", &runtime]);
    if let Some(packages) = packages {
        set_section(&machine.kit.home, "agent", &format!("packages = '{}'", text(packages)))?;
    }
    agent.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let running = Running(agent.spawn()?, agent_of(&machine.kit.home));
    until(|| agent_of(&machine.kit.home).join("agent.door").is_file());
    Ok(running)
}

fn synced(machine: &FarMachine) -> Result<Value, Box<dyn std::error::Error>> {
    let output = sift(&machine.kit.home, &["sync"])?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[test]
fn an_agent_with_the_package_under_its_hash_loads_it_from_there_and_not_from_the_engines_path() -> Tested {
    let machine = far_machine()?;
    let _agent = started(&machine, Some(&machine.packages))?;
    let report = synced(&machine)?;
    assert_eq!(at(&report, "/synced/0/fault"), Value::Null, "{report}");
    assert_eq!(at(&report, "/synced/0/encoded"), at(&report, "/synced/0/passages"), "{report}");
    let status = json(&sift(&machine.kit.home, &["status"])?)?;
    assert!(at(&status, "/model").as_str().is_some_and(|said| said.starts_with("ready on ")), "{status}");
    Ok(())
}

#[test]
fn an_agent_keeps_in_its_folder_the_record_of_a_package_that_a_worker_checked() -> Tested {
    let machine = far_machine()?;
    age(&machine.packages, Duration::from_hours(1))?;
    let agent = started(&machine, Some(&machine.packages))?;
    let report = synced(&machine)?;
    assert_eq!(at(&report, "/synced/0/fault"), Value::Null, "{report}");
    drop(agent);
    let mut told = Vec::new();
    for held in fs::read_dir(agent_of(&machine.kit.home).join("checks"))? {
        told.push(fs::read_to_string(held?.path())?.lines().next().map(str::to_owned));
    }
    let hash = machine.named.file_name().ok_or("a hash")?;
    assert_eq!(told, [Some(text(&machine.packages.join(hash)))]);
    Ok(())
}

fn assert_loads_from_the_engines_path(folder_lacking_it: Option<&str>) -> Tested {
    let machine = far_machine()?;
    let folder = folder_lacking_it.map(|name| machine.kit.root.join(name));
    if let Some(folder) = &folder {
        fs::create_dir_all(folder)?;
    }
    let _agent = started(&machine, folder.as_deref())?;
    let report = synced(&machine)?;
    assert_eq!(
        (at(&report, "/synced/0/encoded"), at(&report, "/synced/0/fault")),
        (json!(0), json!(UNLOADABLE)),
        "{report}"
    );
    Ok(())
}

#[test]
fn an_agent_given_no_packages_folder_loads_from_the_engines_path_and_says_why_that_fails() -> Tested {
    assert_loads_from_the_engines_path(None)
}

#[test]
fn an_agent_whose_packages_folder_lacks_the_package_loads_from_the_engines_path_too() -> Tested {
    assert_loads_from_the_engines_path(Some("empty"))
}

const UNHELD: &str = "the agent holds no files of that model, and it is none that sift provides: put its folder, \
                      named by its hash, into the agent's folder of models' files, then end the agent on its machine \
                      with `sift agent --end` and start it again";

#[derive(Clone, Copy)]
enum Shelving {
    Nowhere,
    OwnFolder,
    Named,
}

fn unplaced_far(shelved: Shelving) -> Result<Value, Box<dyn std::error::Error>> {
    let (kit, model) = modelled()?;
    let far_folder = kit.root.join("far-agent");
    let held = match shelved {
        Shelving::Named => kit.root.join("packages"),
        Shelving::Nowhere | Shelving::OwnFolder => far_folder.join("packages"),
    };
    if !matches!(shelved, Shelving::Nowhere) {
        let package = PathBuf::from(&model);
        copied(&package, &held.join(package.file_name().ok_or("a package folder")?), &[])?;
    }
    let files = papers_in(&kit.root)?;
    let folder = text(&far_folder);
    let mut far = command(Some(&kit.home), &["agent", "--folder", &folder, "--listen", "127.0.0.1:0"]);
    far.args(["--certificate", &text(&files.certificate), "--key", &text(&files.key)]);
    let shelf =
        if matches!(shelved, Shelving::Named) { format!("packages = '{}'\n", text(&held)) } else { String::new() };
    set_section(&kit.home, "agent", &shelf)?;
    far.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut running = Running(far.spawn()?, far_folder.clone());
    let mut said = BufReader::new(running.0.stderr.take().ok_or("the errors")?).lines();
    let line = said.next().ok_or("a line")??;
    let address = line.split_once("listens at ").and_then(|(_, rest)| rest.split_once(": on another"));
    let address = address.ok_or("an address")?.0.to_owned();
    until(|| far_folder.join("agent.door").is_file());
    let token = fs::read_to_string(far_folder.join("agent.token"))?;
    set_package(&kit.home, "model", &model)?;
    let named = format!("address = \"{}@{address}\"\ncertificate = '{}'\n", token.trim(), files.certificate.display());
    set_section(&kit.home, "agent", &named)?;
    let status = json(&sift(&kit.home, &["status"])?)?;
    assert_eq!(at(&status, "/agents/1/fault"), Value::Null, "{status}");
    Ok(at(&status, "/agents/1/unplaced/0/why"))
}

#[test]
fn a_far_engines_model_that_sift_does_not_provide_and_the_agent_lacks_is_refused_with_where_to_put_it() -> Tested {
    assert_eq!(unplaced_far(Shelving::Nowhere)?, json!(UNHELD));
    Ok(())
}

#[test]
fn an_agent_given_no_packages_folder_finds_a_far_engines_model_under_its_own() -> Tested {
    assert_eq!(unplaced_far(Shelving::OwnFolder)?, Value::Null);
    Ok(())
}

#[test]
fn an_agent_answering_a_far_engine_finds_its_model_under_its_packages_folder() -> Tested {
    assert_eq!(unplaced_far(Shelving::Named)?, Value::Null);
    Ok(())
}

#[test]
fn an_agent_given_no_packages_folder_uses_the_model_under_its_own_for_an_engine_of_its_machine_too() -> Tested {
    let machine = far_machine()?;
    let folder = agent_of(&machine.kit.home).join("packages");
    let package = machine.named.file_name().ok_or("a package folder")?;
    copied(&machine.packages.join(package), &folder.join(package), &[])?;
    let _agent = started(&machine, None)?;
    let report = synced(&machine)?;
    assert_eq!(at(&report, "/synced/0/fault"), Value::Null, "{report}");
    assert_eq!(at(&report, "/synced/0/encoded"), at(&report, "/synced/0/passages"), "{report}");
    Ok(())
}

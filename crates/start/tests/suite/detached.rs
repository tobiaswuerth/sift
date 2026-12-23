use std::env;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Command, Stdio};

use sift_start::start;

use crate::Tested;
use crate::orphans::{child_arguments, told};

const TELLER: &str = "detached::telling_child";
const TELLS_FLAG: &str = "--tells";
const STARTER: &str = "detached::naming_child";
const NAMES_FLAG: &str = "--names";

struct Told {
    process: String,
    folder: String,
    rest: Vec<String>,
}

fn after(flag: &str) -> Vec<String> {
    env::args().skip_while(|argument| argument != flag).skip(1).collect()
}

#[test]
fn telling_child() -> Tested {
    if !told(TELLS_FLAG) {
        assert!(!told(TELLS_FLAG));
        return Ok(());
    }
    let given = after(TELLS_FLAG);
    let (address, rest) = given.split_first().ok_or("an address")?;
    let folder = env::current_dir()?.to_string_lossy().into_owned();
    let said = [vec![std::process::id().to_string(), folder], rest.to_vec()].concat();
    TcpStream::connect(address)?.write_all(said.join("\n").as_bytes())?;
    Ok(())
}

#[test]
fn naming_child() -> Tested {
    if !told(NAMES_FLAG) {
        assert!(!told(NAMES_FLAG));
        return Ok(());
    }
    let address = after(NAMES_FLAG).first().cloned().ok_or("an address")?;
    let program = env::current_exe()?;
    let name = program.file_name().ok_or("a name")?;
    assert_eq!(start(Path::new(name), &telling(&address, &[])), Ok(()));
    Ok(())
}

fn telling(address: &str, rest: &[&str]) -> Vec<OsString> {
    let told = std::iter::once(address).chain(rest.iter().copied()).map(OsString::from);
    child_arguments(TELLER, TELLS_FLAG).into_iter().chain(told).collect()
}

fn heard(listener: &TcpListener) -> io::Result<Told> {
    let mut said = String::new();
    listener.accept()?.0.read_to_string(&mut said)?;
    let mut lines = said.split('\n').map(str::to_owned);
    let (process, folder) = (lines.next().unwrap_or_default(), lines.next().unwrap_or_default());
    Ok(Told { process, folder, rest: lines.collect() })
}

#[test]
fn a_detached_child_runs_beside_its_program_and_gets_each_argument_as_it_was_given() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    let program = env::current_exe()?;
    let given = ["a\" --idle 0", "two words", "", "tail\\", "\\\"", "in\\side \\\\\"twice\\\\", "\"", "last"];
    assert_eq!(start(&program, &telling(&address, &given)), Ok(()));
    let told = heard(&listener)?;
    assert_eq!(told.rest, given);
    assert_ne!(told.process, std::process::id().to_string());
    assert_eq!(Some(Path::new(&told.folder)), program.parent());
    Ok(())
}

#[test]
fn a_program_named_without_its_folder_is_the_one_in_the_folder_of_its_starter() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let program = env::current_exe()?;
    let folder = program.parent().ok_or("a folder")?;
    let mut starter = Command::new(&program);
    starter.args(child_arguments(STARTER, NAMES_FLAG)).arg(listener.local_addr()?.to_string());
    let ended = starter.current_dir(folder).stdin(Stdio::null()).output()?;
    assert!(ended.status.success(), "{ended:?}");
    assert_eq!(Path::new(&heard(&listener)?.folder), folder);
    Ok(())
}

#[cfg(unix)]
#[test]
fn a_detached_child_that_ended_leaves_no_entry_in_the_systems_table() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?.to_string();
    assert_eq!(start(&env::current_exe()?, &telling(&address, &[])), Ok(()));
    let process = heard(&listener)?.process;
    let listed = || Command::new("/bin/sh").args(["-c", "kill -0 \"$1\"", "sh", &process]).output();
    let mut known = listed()?;
    while known.status.success() {
        known = listed()?;
    }
    assert_eq!(known.status.code(), Some(1), "{known:?}");
    Ok(())
}

use std::env;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::Duration;

use sift_start::start;

use crate::Tested;
use crate::orphans::{after, child_arguments};

const STAYER: &str = "staying::staying_child";
const STAYS: &str = "--stays=";
const LEAVER: &str = "staying::leaving_child";
const LEAVES: &str = "--leaves=";
const PATIENCE: Duration = Duration::from_secs(5);

pub(crate) fn staying(address: &str) -> Vec<OsString> {
    child_arguments(STAYER, &format!("{STAYS}{address}"))
}

pub(crate) fn arrived(listener: &TcpListener) -> io::Result<TcpStream> {
    let (stream, _peer) = listener.accept()?;
    stream.set_read_timeout(Some(PATIENCE))?;
    Ok(stream)
}

pub(crate) fn answers(stream: &mut TcpStream) -> bool {
    stream.write_all(b"?").is_ok() && stream.read_exact(&mut [0_u8; 1]).is_ok()
}

#[test]
fn staying_child() -> Tested {
    let Some(address) = after(STAYS) else {
        assert_eq!(after(STAYS), None);
        return Ok(());
    };
    if cfg!(unix) {
        io::stdin().read_to_end(&mut Vec::new())?;
    }
    let mut held = TcpStream::connect(address)?;
    let mut asked = [0_u8; 1];
    while held.read(&mut asked)? > 0 {
        held.write_all(&asked)?;
    }
    Ok(())
}

#[test]
fn leaving_child() -> Tested {
    let Some(address) = after(LEAVES) else {
        assert_eq!(after(LEAVES), None);
        return Ok(());
    };
    assert_eq!(start(&env::current_exe()?, &staying(&address)), Ok(()));
    Ok(())
}

#[test]
fn a_detached_child_holds_nothing_of_the_program_that_started_it() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let leaves = format!("{LEAVES}{}", listener.local_addr()?);
    let mut starter = Command::new(env::current_exe()?);
    let piped = starter.args(child_arguments(LEAVER, &leaves)).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut starting = piped.stderr(Stdio::piped()).spawn()?;
    let kept = starting.stdin.take();
    let mut stayer = arrived(&listener)?;
    let ended = starting.wait_with_output()?;
    assert!(ended.status.success(), "{ended:?}");
    assert!(answers(&mut stayer));
    drop(kept);
    Ok(())
}

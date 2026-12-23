use std::env;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use sift_core::time::Deadline;
use sift_start::{Consulted, Consulting, StartFault, consult};
use sift_store::clock::SystemClock;

use crate::Tested;
use crate::orphans::{after, child_arguments};

const SPEAKER: &str = "consulting::speaking_child";
const SPEAKS: &str = "--speaks";
const HOLDS: &str = "--holds=";
const LEAVES: &str = "--leaves=";
const SPOKEN: &str = "test consulting::speaking_child ... ok";
const NOWHERE: &str = "no-address";
const MUCH: usize = 64 << 10;
const AMPLE: Duration = Duration::from_secs(5);
const SHORT: Duration = Duration::from_millis(200);

fn consulted(flag: &str, patience: Duration, most: usize) -> Result<Consulted, StartFault> {
    let clock = SystemClock::default();
    let consulting = Consulting { clock: &clock, deadline: Deadline::within(&clock, patience), most };
    consult(&env::current_exe()?, &child_arguments(SPEAKER, flag), &consulting)
}

#[test]
fn speaking_child() -> Tested {
    if let Some(address) = after(HOLDS) {
        TcpStream::connect(address)?.read_to_end(&mut Vec::new())?;
    }
    if let Some(address) = after(LEAVES) {
        let held = child_arguments(SPEAKER, &format!("{HOLDS}{address}"));
        let heir = Command::new(env::current_exe()?).args(held).spawn()?;
        drop(heir);
    }
    assert_eq!(after(HOLDS).filter(|address| address == NOWHERE), None);
    Ok(())
}

#[test]
fn a_program_is_heard_to_its_end_with_the_code_it_ended_with() -> Tested {
    let Consulted { code, output } = consulted(SPEAKS, AMPLE, MUCH)?;
    let heard = String::from_utf8(output)?;
    assert_eq!((code, heard.lines().any(|line| line == SPOKEN)), (Some(0), true), "{heard}");
    let failed = consulted(&format!("{HOLDS}{NOWHERE}"), AMPLE, MUCH)?;
    assert_ne!(failed.code.ok_or("a code")?, 0);
    Ok(())
}

#[test]
fn a_program_that_hangs_is_ended_at_the_deadline() -> Tested {
    let holding = TcpListener::bind("127.0.0.1:0")?;
    let held = format!("{HOLDS}{}", holding.local_addr()?);
    assert_eq!(consulted(&held, SHORT, MUCH), Err(StartFault::Late));
    assert_eq!(StartFault::Late.to_string(), "it did not end in time");
    Ok(())
}

#[test]
fn a_program_that_ends_and_leaves_another_holding_its_output_is_waited_for_no_longer_than_the_deadline() -> Tested {
    let holding = TcpListener::bind("127.0.0.1:0")?;
    let left = format!("{LEAVES}{}", holding.local_addr()?);
    assert_eq!(consulted(&left, SHORT, MUCH), Err(StartFault::Late));
    Ok(())
}

#[test]
fn a_program_that_says_more_than_it_may_is_refused_with_the_bound() {
    let refused = consulted(SPEAKS, AMPLE, SPOKEN.len());
    assert_eq!(refused, Err(StartFault::Wordy { most: SPOKEN.len() }));
    assert_eq!(StartFault::Wordy { most: 5 }.to_string(), "it said more than 5 bytes");
}

#[test]
fn a_program_that_is_not_there_is_refused_with_the_reason_of_the_system() {
    let clock = SystemClock::default();
    let consulting = Consulting { clock: &clock, deadline: Deadline::within(&clock, AMPLE), most: MUCH };
    let refused = consult(Path::new("definitely-not-a-program-sift"), &[], &consulting);
    assert!(matches!(refused, Err(StartFault::Failed(_))), "{refused:?}");
}

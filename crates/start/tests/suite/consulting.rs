use std::env;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use sift_core::held::locked;
use sift_core::time::{Clock, Deadline, Moment};
use sift_start::{Consulted, Consulting, StartFault, await_end, consult};
use sift_store::clock::SystemClock;

use crate::Tested;
use crate::orphans::{after, child_arguments};
use crate::staying::{answers, arrived, staying};

const SPEAKER: &str = "consulting::speaking_child";
const SPEAKS: &str = "--speaks";
const HOLDS: &str = "--holds=";
const LEAVES: &str = "--leaves=";
const SPOKEN: &str = "test consulting::speaking_child ... ok";
const NOWHERE: &str = "no-address";
const FAILED: i32 = 101;
const MUCH: usize = 64 << 10;
const AMPLE: Duration = Duration::from_secs(5);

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
    assert_eq!(failed.code, Some(FAILED));
    Ok(())
}

#[test]
fn a_program_that_waits_for_its_input_finds_the_end_of_it() -> Tested {
    let clock = SystemClock::default();
    let consulting = Consulting { clock: &clock, deadline: Deadline::within(&clock, AMPLE), most: MUCH };
    let sorted = consult(Path::new("sort"), &[], &consulting)?;
    assert_eq!(sorted, Consulted { code: Some(0), output: Vec::new() });
    Ok(())
}

struct Attended {
    listener: TcpListener,
    met: Mutex<Option<TcpStream>>,
    nanos: AtomicU64,
}

impl Attended {
    fn advance(&self, span: Duration) {
        self.nanos.fetch_add(Moment::default().after(span).nanos(), Ordering::SeqCst);
    }
}

impl Clock for Attended {
    fn now(&self) -> Moment {
        Moment::at(self.nanos.load(Ordering::SeqCst))
    }

    fn rest(&self, span: Duration) {
        let mut met = locked(&self.met);
        if met.is_none() {
            *met = arrived(&self.listener).ok();
            self.advance(AMPLE);
        }
        drop(met);
        self.advance(span);
    }
}

#[test]
fn a_program_that_hangs_is_ended_at_the_deadline() -> Tested {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let hangs = staying(&listener.local_addr()?.to_string());
    let clock = Attended { listener, met: Mutex::default(), nanos: AtomicU64::default() };
    let consulting = Consulting { clock: &clock, deadline: Deadline::within(&clock, AMPLE), most: MUCH };
    assert_eq!(consult(&env::current_exe()?, &hangs, &consulting), Err(StartFault::Late));
    assert!(!answers(locked(&clock.met).as_mut().ok_or("the program came")?));
    assert_eq!(StartFault::Late.to_string(), "it did not end in time");
    Ok(())
}

#[test]
fn a_program_that_ends_and_leaves_another_holding_its_output_is_waited_for_no_longer_than_the_deadline() -> Tested {
    let holding = TcpListener::bind("127.0.0.1:0")?;
    let left = child_arguments(SPEAKER, &format!("{LEAVES}{}", holding.local_addr()?));
    let clock = Attended { listener: holding, met: Mutex::default(), nanos: AtomicU64::default() };
    let consulting = Consulting { clock: &clock, deadline: Deadline::within(&clock, AMPLE), most: MUCH };
    assert_eq!(consult(&env::current_exe()?, &left, &consulting), Err(StartFault::Late));
    Ok(())
}

#[derive(Default)]
struct Rested {
    nanos: AtomicU64,
    rests: AtomicU64,
}

impl Clock for Rested {
    fn now(&self) -> Moment {
        Moment::at(self.nanos.load(Ordering::SeqCst))
    }

    fn rest(&self, span: Duration) {
        self.rests.fetch_add(1, Ordering::SeqCst);
        self.nanos.fetch_add(Moment::default().after(span).nanos(), Ordering::SeqCst);
    }
}

#[test]
fn the_end_of_a_program_is_waited_for_until_it_comes_and_for_five_seconds_at_most() {
    let waited = |ends_at: u64| {
        let (clock, mut looks) = (Rested::default(), 0_u64);
        await_end(&clock, &mut || {
            looks = looks.saturating_add(1);
            looks < ends_at
        });
        (looks, clock.rests.load(Ordering::SeqCst))
    };
    assert_eq!([waited(1), waited(4), waited(u64::MAX)], [(1, 0), (4, 3), (501, 500)]);
}

#[test]
fn a_program_that_says_more_than_it_may_is_refused_with_the_bound_though_it_goes_on() -> Tested {
    let whole = consulted(SPEAKS, AMPLE, MUCH)?.output.len();
    assert_eq!(consulted(SPEAKS, AMPLE, whole)?.output.len(), whole);
    let bound = whole.saturating_sub(1);
    assert_eq!(consulted(SPEAKS, AMPLE, bound), Err(StartFault::Wordy { most: bound }));
    let holding = TcpListener::bind("127.0.0.1:0")?;
    let held = format!("{HOLDS}{}", holding.local_addr()?);
    assert_eq!(consulted(&held, AMPLE, 5), Err(StartFault::Wordy { most: 5 }));
    assert_eq!(StartFault::Wordy { most: 5 }.to_string(), "it said more than 5 bytes");
    Ok(())
}

#[test]
fn a_program_that_is_not_there_is_refused_with_the_reason_of_the_system() {
    let clock = SystemClock::default();
    let consulting = Consulting { clock: &clock, deadline: Deadline::within(&clock, AMPLE), most: MUCH };
    let refused = consult(Path::new("definitely-not-a-program-sift"), &[], &consulting);
    let missing = Command::new("definitely-not-a-program-sift").spawn().err().map(|error| error.to_string());
    assert_eq!(refused.err(), missing.map(StartFault::Failed));
}

use std::env;
use std::hint::black_box;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};

use sift_start::{Watched, spawn, watched};

use crate::Tested;
use crate::orphans::{after, child_arguments, told};
use crate::staying::{answers, arrived};

const WORKER: &str = "working::working_child";
const WORKS: &str = "--works=";
const THROUGH_A_CHILD: &str = "--works-through-a-child=";
const BESIDE_A_CHILD: &str = "--waits-beside-a-child-that-works=";
const ONCE: &str = "--works-once";
const TURNS: u64 = 4_000_000;
const MOST_ROUNDS: usize = 100;

fn work() {
    let sum = (0..TURNS).fold(0_u64, |sum, turn| black_box(sum.wrapping_mul(31).wrapping_add(turn)));
    assert_ne!(sum, 0);
}

fn work_through_a_child() -> Tested {
    let worked = Command::new(env::current_exe()?).args(child_arguments(WORKER, ONCE)).output()?;
    assert!(worked.status.success());
    Ok(())
}

fn work_when_asked(address: &str, work: fn() -> Tested) -> Tested {
    let mut held = TcpStream::connect(address)?;
    let mut asked = [0_u8; 1];
    while held.read(&mut asked)? > 0 {
        work()?;
        held.write_all(&asked)?;
    }
    Ok(())
}

#[test]
fn working_child() -> Tested {
    if told(ONCE) {
        work();
    }
    if let Some(address) = after(WORKS) {
        work_when_asked(&address, || {
            work();
            Ok(())
        })?;
    }
    if let Some(address) = after(THROUGH_A_CHILD) {
        work_when_asked(&address, work_through_a_child)?;
    }
    if let Some(address) = after(BESIDE_A_CHILD) {
        let arguments = child_arguments(WORKER, &format!("{WORKS}{address}"));
        assert!(Command::new(env::current_exe()?).args(arguments).output()?.status.success());
    }
    assert!(after(WORKS).is_none() || !told(ONCE));
    Ok(())
}

struct Working {
    child: Child,
    link: TcpStream,
    seen: Watched,
}

impl Working {
    fn start(flag: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let arguments = child_arguments(WORKER, &format!("{flag}{}", listener.local_addr()?));
        let child = spawn(&env::current_exe()?, &arguments, None)?;
        let seen = watched(&child).ok_or("the child cannot be watched")?;
        Ok(Self { child, link: arrived(&listener)?, seen })
    }

    fn round(&mut self) {
        assert!(answers(&mut self.link), "the child ended");
    }

    fn end(mut self) -> Tested {
        drop(self.link);
        assert!(self.child.wait()?.success());
        Ok(())
    }
}

fn assert_moves(flag: &str) -> Tested {
    let mut working = Working::start(flag)?;
    working.round();
    let before = working.seen.worked().ok_or("the child cannot be read")?;
    for _ in 0..MOST_ROUNDS {
        if working.seen.worked() > Some(before) {
            break;
        }
        working.round();
    }
    assert!(working.seen.worked() > Some(before), "{before} after {MOST_ROUNDS} rounds of work");
    working.end()
}

#[test]
fn the_processor_time_of_a_child_that_works_moves() -> Tested {
    assert_moves(WORKS)
}

#[test]
fn the_processor_time_of_a_child_whose_own_child_works_moves() -> Tested {
    assert_moves(THROUGH_A_CHILD)
}

#[test]
fn the_processor_time_of_a_child_counts_what_its_own_child_works_while_that_one_still_runs() -> Tested {
    assert_moves(BESIDE_A_CHILD)
}

#[test]
fn the_processor_time_of_a_child_that_waits_for_its_input_stands_still() -> Tested {
    let mut waiting = Working::start(WORKS)?;
    waiting.round();
    let stood = (0..MOST_ROUNDS).any(|_| {
        let before = waiting.seen.worked();
        (0..10).for_each(|_| work());
        before.is_some() && waiting.seen.worked() == before
    });
    assert!(stood);
    waiting.end()
}

#[test]
fn a_child_that_has_ended_shows_the_same_or_nothing_and_no_fault() -> Tested {
    let mut child = Command::new(env::current_exe()?).arg("--list").stdout(Stdio::null()).spawn()?;
    let seen = watched(&child);
    assert!(child.wait()?.success());
    let after = [(); 2].map(|()| seen.as_ref().and_then(Watched::worked));
    assert_eq!(after[0], after[1]);
    Ok(())
}

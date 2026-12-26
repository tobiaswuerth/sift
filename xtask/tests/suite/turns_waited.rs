use std::cell::{Cell, RefCell};
use std::fs;
use std::path::Path;
use std::time::Duration;

use xtask::holds::shared;
use xtask::steps::{Check, Gate, Step};
use xtask::turns::{self, Asked, Clock, GLANCE, Holder, PATIENCE, UNSAID};

use crate::turns::{
    BAR, TRACE, UNKNOWN, VERSION, WAITING, bar_since, beside_the_record, free, held, ran, repository, taken,
};
use crate::{Heard, START, Tested, Ticking, fail, heard, pass};

struct Acting<'a> {
    at: Cell<Duration>,
    rests: Cell<u32>,
    act: &'a dyn Fn(u32) -> Duration,
}

impl<'a> Acting<'a> {
    fn on(act: &'a dyn Fn(u32) -> Duration) -> Self {
        Self { at: Cell::new(START), rests: Cell::new(0), act }
    }
}

impl Clock for Acting<'_> {
    fn now(&self) -> Duration {
        self.at.get()
    }

    fn rest(&self, _span: Duration) {
        self.rests.set(self.rests.get().saturating_add(1));
        self.at.set((self.act)(self.rests.get()));
    }
}

const FORTY_MINUTES_OF_RESTS: u32 = 480;

fn waited(root: &Path, clock: &dyn Clock) -> Heard {
    heard(|say| turns::alone(&Asked { root, run: "gate later", clock, above: None }, say, |_| true))
}

const fn after(rests: u32) -> Duration {
    START.saturating_add(GLANCE.saturating_mul(rests))
}

#[test]
fn a_run_that_finds_the_turn_held_says_who_holds_it_waits_and_starts_when_the_holder_ends() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let holder = held(root, Some(&bar_since(Duration::from_mins(5))))?;
    let clock = Ticking::freeing(3, holder);
    let steps = [Step { name: "tests", check: Check::Build(VERSION) }];
    let plan = Gate { full: &steps, bar: &steps, clock: &clock };
    let waited = format!("{WAITING} {BAR}, for 5 min");
    assert_eq!(ran(&["gate", "tests"], root, &plan), pass(&[waited.as_str(), "pass tests"]));
    assert_eq!(clock.now(), after(3));
    assert_eq!((turns::record(root)?.exists(), free(root)?), (false, true));
    Ok(())
}

#[test]
fn a_run_that_waits_past_its_deadline_fails_naming_the_holder_and_never_starts_beside_it() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let before = bar_since(Duration::from_mins(5));
    let holder = held(root, Some(&before))?;
    let clock = Ticking::started();
    let steps = [Step { name: "tests", check: Check::Build(TRACE) }];
    let plan = Gate { full: &steps, bar: &steps, clock: &clock };
    let waited = format!("{WAITING} {BAR}, for 5 min");
    let given_up = format!(
        "the turn of this repository is still held after a wait of 40 min, by {BAR}, for 45 min: run this again when \
         it has ended"
    );
    assert_eq!(ran(&["gate", "tests"], root, &plan), fail(&[waited.as_str(), given_up.as_str()]));
    assert_eq!(clock.now(), START.saturating_add(PATIENCE));
    assert!(!root.join("traced").exists());
    assert_eq!(fs::read_to_string(turns::record(root)?)?, before.written());
    drop(holder);
    assert_eq!(ran(&["gate", "tests"], root, &plan), pass(&["pass tests"]));
    assert!(root.join("traced").is_dir());
    Ok(())
}

#[test]
fn a_record_left_by_a_holder_that_is_gone_holds_nobody_up() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    drop(held(root, Some(&bar_since(Duration::from_hours(3))))?);
    let clock = Ticking::started();
    let steps =
        [Step { name: "tests", check: Check::Build(VERSION) }, Step { name: "more", check: Check::Command(UNKNOWN) }];
    let plan = Gate { full: &steps, bar: &steps, clock: &clock };
    assert_eq!(ran(&["gate"], root, &plan), fail(&["pass tests", "FAIL more", "the steps that failed: more"]));
    assert_eq!(clock.now(), START);
    assert_eq!((turns::record(root)?.exists(), free(root)?), (false, true));
    Ok(())
}

#[test]
fn a_holder_that_has_not_said_what_it_is_is_waited_for_all_the_same() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let unsaid = format!("{WAITING} {UNSAID}");
    assert_eq!(waited(root, &Ticking::freeing(1, held(root, None)?)), pass(&[unsaid.as_str()]));
    fs::write(turns::record(root)?, "bar\n/fictional/checkout\nnot a number\n7\n")?;
    assert_eq!(waited(root, &Ticking::freeing(1, held(root, None)?)), pass(&[unsaid.as_str()]));
    Ok(())
}

#[test]
fn a_wait_is_as_long_as_the_run_has_waited_whatever_the_clock_of_the_wall_is_set_to() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let holder = RefCell::new(Some(held(root, None)?));
    let days = |rests: u32| {
        if rests == 3 {
            drop(holder.take());
        }
        START.saturating_add(Duration::from_hours(24 * u64::from(rests)))
    };
    let ahead = Acting::on(&days);
    assert!(waited(root, &ahead).green);
    assert_eq!(ahead.rests.get(), 3);
    let held_on = held(root, None)?;
    let hours = |rests: u32| START.saturating_sub(Duration::from_hours(u64::from(rests)));
    let back = Acting::on(&hours);
    assert!(!waited(root, &back).green);
    assert_eq!(back.rests.get(), FORTY_MINUTES_OF_RESTS);
    drop(held_on);
    Ok(())
}

#[test]
fn a_waiter_names_each_holder_that_follows_and_waits_forty_minutes_for_each() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let record = turns::record(root)?;
    let holder = RefCell::new(Some(held(root, Some(&bar_since(Duration::ZERO)))?));
    let next = Holder { run: "gate tests".to_owned(), process: 5151, ..bar_since(Duration::ZERO) };
    let act = |rests: u32| {
        match rests {
            400 => fs::write(&record, next.written()).unwrap_or_default(),
            800 => drop(holder.take()),
            _ => {}
        }
        START
    };
    let clock = Acting::on(&act);
    let first = format!("{WAITING} {BAR}, for 0 s");
    let second = format!("{WAITING} `cargo xtask gate tests` in /fictional/checkout (process 5151), for 0 s");
    assert_eq!(waited(root, &clock), pass(&[first.as_str(), second.as_str()]));
    assert_eq!(clock.rests.get(), 800);
    Ok(())
}

#[test]
fn a_run_that_comes_later_does_not_overtake_one_that_waits() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let holder = RefCell::new(Some(held(root, None)?));
    let later = RefCell::new(None);
    let act = |_: u32| {
        drop(holder.take());
        later.replace(Some(waited(root, &Ticking::started())));
        START
    };
    let clock = Acting::on(&act);
    let said = format!("{WAITING} {UNSAID}");
    assert_eq!(waited(root, &clock), pass(&[said.as_str()]));
    assert_eq!(clock.rests.get(), 1);
    let given_up = format!(
        "the turn of this repository is still held after a wait of 40 min, by {UNSAID}: run this again when it has \
         ended"
    );
    assert_eq!(later.take(), Some(fail(&[said.as_str(), given_up.as_str()])));
    assert!(free(root)?);
    Ok(())
}

#[test]
fn a_run_that_finds_the_line_full_waits_for_a_place_in_it() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let clock = Ticking::freeing(2, taken(root, "line-15")?);
    let said = format!("{WAITING} {UNSAID}");
    assert_eq!(waited(root, &clock), pass(&[said.as_str()]));
    assert_eq!(clock.now(), after(2));
    let past = taken(root, "line-16")?;
    assert_eq!(waited(root, &Ticking::started()), pass(&[]));
    drop(past);
    Ok(())
}

#[test]
fn a_run_waits_for_the_programs_a_killed_run_left_and_not_for_those_of_one_that_ended_in_order() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    drop(held(root, Some(&bar_since(Duration::from_mins(5))))?);
    drop(taken(root, "started")?);
    let clock = Ticking::freeing(2, shared(&beside_the_record(root, "started")?)?);
    let left = format!(
        "{WAITING} the programs that `cargo xtask bar` in /fictional/checkout (process 4242, which was ended) left \
         running"
    );
    assert_eq!(waited(root, &clock), pass(&[left.as_str()]));
    assert_eq!(clock.now(), after(2));
    let lingering = shared(&beside_the_record(root, "started")?)?;
    assert_eq!(waited(root, &Ticking::started()), pass(&[]));
    drop(lingering);
    Ok(())
}

#[test]
fn a_run_that_writes_the_ledger_waits_for_a_recording_command_and_gives_up_after_ten_minutes() -> Tested {
    use xtask::recording::{RECORDING_ELSEWHERE, RECORDING_PATIENCE, patient};
    let folder = tempfile::tempdir()?;
    let root = folder.path();
    let lock = root.join("target/recording.lock");
    crate::put(root, "target/recording.lock", "")?;
    let held = xtask::holds::whole(&lock)?.ok_or("nobody else holds the lock")?;
    let freeing = Ticking::freeing(3, held);
    let mut acted = 0_u8;
    let waited = heard(|say| {
        patient(root, &freeing, say, || {
            acted = acted.saturating_add(1);
            true
        })
    });
    assert_eq!((waited, acted), (pass(&[]), 1));
    assert_eq!(freeing.now().saturating_sub(START), GLANCE.saturating_mul(3));
    let again = xtask::holds::whole(&lock)?.ok_or("nobody else holds the lock")?;
    let waiting = Ticking::started();
    assert_eq!(heard(|say| patient(root, &waiting, say, || true)), fail(&[RECORDING_ELSEWHERE]));
    assert_eq!(waiting.now().saturating_sub(START), RECORDING_PATIENCE);
    drop(again);
    assert_eq!(heard(|say| patient(root, &Ticking::started(), say, || false)), fail(&[]));
    Ok(())
}

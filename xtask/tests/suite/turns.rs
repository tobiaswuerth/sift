use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use tempfile::tempdir;
use xtask::commands::run;
use xtask::processes::Run;
use xtask::steps::{Check, Gate, Step};
use xtask::turns::{self, Above, Asked, Clock, ENDED_ABOVE, GLANCE, Holder, PATIENCE, UNSAID, Wall, spoken};

use crate::{Heard, START, Tested, Ticking, fail, failure, heard, pass, put};

const VERSION: Run = Run::plain("cargo", &["--version"]);
const UNKNOWN: Run = Run::plain("cargo", &["no-such-subcommand-for-the-gate"]);
const TRACE: Run = Run::plain("cargo", &["new", "--lib", "--vcs", "none", "--quiet", "traced"]);
const WAITING: &str = "waiting up to 40 min for the turn of this repository, held by";
const BAR: &str = "`cargo xtask bar` in /fictional/checkout (process 4242)";

fn lock(root: &Path) -> io::Result<fs::File> {
    let record = turns::record(root)?;
    let folder = record.parent().unwrap_or(root);
    fs::create_dir_all(folder)?;
    fs::File::options().create(true).truncate(false).write(true).open(folder.join("lock"))
}

fn free(root: &Path) -> io::Result<bool> {
    match lock(root)?.try_lock() {
        Ok(()) => Ok(true),
        Err(fs::TryLockError::WouldBlock) => Ok(false),
        Err(fs::TryLockError::Error(error)) => Err(error),
    }
}

fn bar_since(before: Duration) -> Holder {
    Holder {
        run: "bar".to_owned(),
        checkout: "/fictional/checkout".to_owned(),
        process: 4242,
        since: START.saturating_sub(before),
    }
}

fn held(root: &Path, holder: Option<&Holder>) -> io::Result<fs::File> {
    let lock = lock(root)?;
    lock.try_lock()?;
    if let Some(holder) = holder {
        fs::write(turns::record(root)?, holder.written())?;
    }
    Ok(lock)
}

fn ran(words: &[&str], root: &Path, plan: &Gate<'_>) -> Heard {
    let arguments: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
    heard(|say| run(&arguments, root, plan, say))
}

fn repository() -> io::Result<tempfile::TempDir> {
    let folder = tempdir()?;
    crate::repository(folder.path())?;
    Ok(folder)
}

#[test]
fn a_run_alone_holds_the_turn_while_it_acts_and_gives_it_back_whatever_the_result() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let clock = Ticking::started();
    let asked = Asked { root, run: "gate tests", clock: &clock, above: None };
    let record = turns::record(root)?;
    let mut seen = None;
    let mut open = None;
    let acted = heard(|say| {
        turns::alone(&asked, say, |_| {
            seen = fs::read_to_string(&record).ok().as_deref().and_then(Holder::read);
            open = free(root).ok();
            true
        })
    });
    assert_eq!(acted, pass(&[]));
    let own = Holder {
        run: "gate tests".to_owned(),
        checkout: root.display().to_string(),
        process: std::process::id(),
        since: START,
    };
    assert_eq!(seen, Some(own));
    assert_eq!(open, Some(false));
    assert_eq!((record.exists(), free(root)?), (false, true));
    assert_eq!(heard(|say| turns::alone(&asked, say, |_| false)), fail(&[]));
    assert_eq!((record.exists(), free(root)?), (false, true));
    assert_eq!(clock.now(), START);
    Ok(())
}

#[test]
fn a_run_that_finds_the_turn_held_says_who_holds_it_waits_and_starts_when_the_holder_ends() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let holder = held(root, Some(&bar_since(Duration::from_mins(5))))?;
    let clock = Ticking::freeing(3, holder);
    let steps = [Step { name: "tests", check: Check::Command(VERSION) }];
    let plan = Gate { full: &steps, bar: &steps, alone: &["tests"], clock: &clock };
    let waited = format!("{WAITING} {BAR}, for 5 min");
    assert_eq!(ran(&["gate", "tests"], root, &plan), pass(&[waited.as_str(), "pass tests"]));
    assert_eq!(clock.now(), START.saturating_add(GLANCE.saturating_mul(3)));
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
    let steps = [Step { name: "tests", check: Check::Command(TRACE) }];
    let plan = Gate { full: &steps, bar: &steps, alone: &["tests"], clock: &clock };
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
        [Step { name: "tests", check: Check::Command(VERSION) }, Step { name: "more", check: Check::Command(UNKNOWN) }];
    let plan = Gate { full: &steps, bar: &steps, alone: &["tests"], clock: &clock };
    assert_eq!(ran(&["gate"], root, &plan), fail(&["pass tests", "FAIL more"]));
    assert_eq!(clock.now(), START);
    assert_eq!((turns::record(root)?.exists(), free(root)?), (false, true));
    Ok(())
}

#[test]
fn a_holder_that_has_not_said_what_it_is_is_waited_for_all_the_same() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let clock = Ticking::freeing(1, held(root, None)?);
    let asked = Asked { root, run: "gate tests", clock: &clock, above: None };
    let waited = format!("{WAITING} {UNSAID}");
    assert_eq!(heard(|say| turns::alone(&asked, say, |_| true)), pass(&[waited.as_str()]));
    fs::write(turns::record(root)?, "bar\n/fictional/checkout\nnot a number\n7\n")?;
    let unread = Ticking::freeing(1, held(root, None)?);
    let again = Asked { root, run: "gate tests", clock: &unread, above: None };
    assert_eq!(heard(|say| turns::alone(&again, say, |_| true)), pass(&[waited.as_str()]));
    Ok(())
}

#[test]
fn a_run_of_light_steps_and_a_bar_that_passed_already_take_no_turn() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    let clock = Ticking::started();
    let steps = [
        Step { name: "format", check: Check::Command(VERSION) },
        Step { name: "tests", check: Check::Command(VERSION) },
    ];
    let plan = Gate { full: &steps, bar: &steps, alone: &["tests"], clock: &clock };
    assert_eq!(ran(&["bar"], root, &plan), pass(&["pass format", "pass tests"]));
    let holder = held(root, Some(&bar_since(Duration::ZERO)))?;
    assert_eq!(ran(&["gate", "format"], root, &plan), pass(&["pass format"]));
    assert_eq!(ran(&["bar"], root, &plan), pass(&["pass bar: this tree passed it already"]));
    assert_eq!(clock.now(), START);
    drop(holder);
    Ok(())
}

#[test]
fn a_run_goes_ahead_under_the_run_that_started_it_and_under_no_other_record() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let started_by = bar_since(Duration::ZERO);
    let holder = held(root, Some(&started_by))?;
    let record = turns::record(root)?;
    let clock = Ticking::started();
    let under = |above: &Above| {
        let asked = Asked { root, run: "gate tests", clock: &clock, above: Some(above) };
        heard(|say| turns::alone(&asked, say, |_| true))
    };
    let handed = Above { process: 4242, since: START, record: record.clone() };
    assert_eq!(under(&handed), pass(&[]));
    assert_eq!(fs::read_to_string(&record)?, started_by.written());
    assert!(!free(root)?);
    let other_process = Above { process: 4243, since: START, record: record.clone() };
    let other_start =
        Above { process: 4242, since: START.saturating_add(Duration::from_secs(1)), record: record.clone() };
    for foreign in [&other_process, &other_start, &Above::default()] {
        assert_eq!(under(foreign), fail(&[ENDED_ABOVE]), "{foreign:?}");
    }
    let next = Holder { process: 5151, ..bar_since(Duration::ZERO) };
    fs::write(&record, next.written())?;
    assert_eq!(under(&handed), fail(&[ENDED_ABOVE]));
    drop(holder);
    fs::remove_file(&record)?;
    assert_eq!(under(&handed), fail(&[ENDED_ABOVE]));
    assert_eq!(clock.now(), START);
    Ok(())
}

#[test]
fn what_a_run_is_told_of_the_turn_above_it_names_the_holder_and_the_record() {
    let told = Above { process: 4242, since: START, record: "/fictional/git folder/sift-turn/holder".into() };
    let said = format!("4242 {} /fictional/git folder/sift-turn/holder", START.as_secs());
    assert_eq!(told.told("/fictional/git folder/sift-turn/holder"), said);
    assert_eq!(Above::read(&said), Some(told));
    for unreadable in ["", "4242", "4242 7", "x 7 /fictional/holder", "4242 y /fictional/holder", "/fictional/holder"] {
        assert_eq!(Above::read(unreadable), None, "{unreadable:?}");
    }
}

#[test]
fn the_bar_waits_for_the_turn_as_the_gate_does() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "AGENTS.md", "a")?;
    let clock = Ticking::freeing(2, held(root, Some(&bar_since(Duration::from_mins(5))))?);
    let steps = [
        Step { name: "format", check: Check::Command(VERSION) },
        Step { name: "ratchet-tests", check: Check::Command(VERSION) },
    ];
    let plan = Gate { full: &[], bar: &steps, alone: &["ratchet-tests"], clock: &clock };
    let waited = format!("{WAITING} {BAR}, for 5 min");
    assert_eq!(ran(&["bar"], root, &plan), pass(&[waited.as_str(), "pass format", "pass ratchet-tests"]));
    assert_eq!(clock.now(), START.saturating_add(GLANCE.saturating_mul(2)));
    assert_eq!((turns::record(root)?.exists(), free(root)?), (false, true));
    Ok(())
}

#[test]
fn a_run_outside_a_repository_cannot_take_a_turn_and_says_why() -> Tested {
    let folder = tempdir()?;
    let root = folder.path();
    let clock = Ticking::started();
    let steps = [Step { name: "tests", check: Check::Command(TRACE) }];
    let plan = Gate { full: &steps, bar: &steps, alone: &["tests"], clock: &clock };
    let why = failure(xtask::files::git_folder(root));
    let refused = format!("the turn of this repository cannot be taken: {why}");
    assert!(why.starts_with("git rev-parse --path-format=absolute --git-common-dir failed: "));
    assert_eq!(ran(&["gate", "tests"], root, &plan), fail(&[refused.as_str()]));
    assert!(!root.join("traced").exists());
    Ok(())
}

#[test]
fn a_turn_whose_record_cannot_be_removed_fails_the_run_and_is_free_all_the_same() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let clock = Ticking::started();
    let asked = Asked { root, run: "gate tests", clock: &clock, above: None };
    let record = turns::record(root)?;
    let mut blocked = Ok(());
    let acted = heard(|say| {
        turns::alone(&asked, say, |_| {
            blocked = fs::remove_file(&record).and_then(|()| fs::create_dir(&record));
            true
        })
    });
    blocked?;
    let why = failure(fs::remove_file(&record));
    assert_eq!(acted, fail(&[format!("the turn of this repository could not be given back: {why}").as_str()]));
    assert!(free(root)?);
    Ok(())
}

#[test]
fn the_proving_commands_wait_for_the_turn_and_a_wrong_platform_is_refused_at_once() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    put(root, "crates/one/src/lib.rs", "fn alpha() {}\n")?;
    put(root, "xtask/src/lib.rs", "")?;
    let holder = held(root, Some(&bar_since(Duration::ZERO)))?;
    let host = if std::env::consts::OS == "windows" { "windows" } else { "unix" };
    let other = if host == "windows" { "unix" } else { "windows" };
    let waited = format!("{WAITING} {BAR}, for 0 s");
    let given_up = format!(
        "the turn of this repository is still held after a wait of 40 min, by {BAR}, for 40 min: run this again when \
         it has ended"
    );
    for words in [&["prove", "crates/one"][..], &["mutants", host]] {
        let clock = Ticking::started();
        let plan = Gate { full: &[], bar: &[], alone: &[], clock: &clock };
        assert_eq!(ran(words, root, &plan), fail(&[waited.as_str(), given_up.as_str()]), "{words:?}");
    }
    let clock = Ticking::started();
    let plan = Gate { full: &[], bar: &[], alone: &[], clock: &clock };
    let wrong_host = "mutants for one platform run on a host of that platform: the Linux-only ones run in WSL";
    assert_eq!(ran(&["mutants", other], root, &plan), fail(&[wrong_host]));
    assert_eq!(clock.now(), START);
    drop(holder);
    Ok(())
}

#[test]
fn a_holder_is_written_and_read_back_and_a_record_cut_short_is_no_holder() {
    let holder = bar_since(Duration::from_secs(90));
    let written = holder.written();
    assert_eq!(written, format!("bar\n/fictional/checkout\n4242\n{}\n", START.as_secs().saturating_sub(90)));
    assert_eq!(Holder::read(&written), Some(holder));
    for cut in ["", "bar\n", "bar\n/fictional/checkout\n", "bar\n/fictional/checkout\n4242\n"] {
        assert_eq!(Holder::read(cut), None, "{cut:?}");
    }
    assert_eq!(Holder::read("bar\n/fictional/checkout\n4242\nlater\n"), None);
    assert_eq!(Holder::read("bar\n/fictional/checkout\n-1\n7\n"), None);
}

#[test]
fn a_span_is_spoken_in_the_largest_unit_that_shows_at_least_two_of_it() {
    let spans = [
        (0, "0 s"),
        (119, "119 s"),
        (120, "2 min"),
        (7_199, "119 min"),
        (7_200, "2 h"),
        (172_799, "47 h"),
        (172_800, "2 days"),
        (700_000, "8 days"),
    ];
    for (seconds, said) in spans {
        assert_eq!(spoken(Duration::from_secs(seconds)), said);
    }
}

#[test]
fn the_wall_clock_tells_the_time_since_1970_and_rests_for_the_span_asked() {
    let before = Wall.now();
    Wall.rest(Duration::from_millis(2));
    let rested = Wall.now().saturating_sub(before);
    assert!(before > Duration::from_secs(1_700_000_000), "{before:?}");
    assert!(rested >= Duration::from_millis(1), "{rested:?}");
}

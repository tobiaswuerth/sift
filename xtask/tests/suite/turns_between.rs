use std::cell::RefCell;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use xtask::holds::whole;
use xtask::mutations::{Selection, mutate, mutating};
use xtask::processes::{Run, USUAL, ran};
use xtask::programs::handed;
use xtask::steps::{Check, Gate, Step};
use xtask::turns::{self, Asked, Clock, Wall};

use crate::turns::{beside_the_record, free, repository};
use crate::{START, Tested, Ticking, fail, failure, heard, pass};

const CHILD: &str = "turns_between::a_process_of_its_own";
const PART: &str = "SIFT_TEST_TURN_PART";
const ROOT: &str = "SIFT_TEST_TURN_ROOT";
const HELD: &str = "the turn is held";
const LINGERS: &str = "the program goes on";
const LEASH: &str = "leash";
const ROUNDS: usize = 10;
const TOGETHER: usize = 4;
const TRIES: usize = 5_000;

struct Brisk;

impl Clock for Brisk {
    fn now(&self) -> Duration {
        Wall.now()
    }

    fn rest(&self, _span: Duration) {
        Wall.rest(Duration::from_millis(1));
    }
}

fn started(part: &str, root: &Path) -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--exact", CHILD]).env(PART, part).env(ROOT, root).stdin(Stdio::piped()).stdout(Stdio::piped());
    Ok(command)
}

fn says(text: &str) -> io::Result<()> {
    let mut out = io::stdout();
    writeln!(out, "\n{text}")?;
    out.flush()
}

fn heard_from(child: &mut Child, text: &str) -> io::Result<()> {
    let out = child.stdout.as_mut().ok_or_else(|| io::Error::other("no output to read"))?;
    for line in BufReader::new(out).lines() {
        if line? == text {
            return Ok(());
        }
    }
    Err(io::Error::other(format!("the child ended without saying: {text}")))
}

fn holding(root: &Path, act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> crate::Heard {
    let clock = Ticking::started();
    heard(|say| turns::alone(&Asked { root, run: "gate tests", clock: &clock, above: None }, say, act))
}

fn lingering(root: &Path) -> io::Result<()> {
    says(LINGERS)?;
    fs::File::options().write(true).open(root.join(LEASH))?.lock()
}

fn alternating(root: &Path) -> crate::Heard {
    let inside = root.join("inside");
    let entered = || fs::File::create_new(&inside).and_then(|_| fs::remove_file(&inside)).is_ok();
    let asked = Asked { root, run: "gate tests", clock: &Brisk, above: None };
    let green = (0..ROUNDS).all(|_| turns::alone(&asked, &mut |_| {}, |_| entered()));
    crate::Heard { green, said: Vec::new() }
}

fn nested(root: &Path) -> crate::Heard {
    let clock = Ticking::started();
    let steps = [Step { name: "tests", check: Check::Build(Run::plain("cargo", &["--version"])) }];
    let plan = Gate { full: &steps, bar: &steps, clock: &clock };
    heard(|say| xtask::commands::run(&["gate".to_owned()], root, &plan, say))
}

#[test]
fn a_process_of_its_own() -> Tested {
    let Some(root) = std::env::var_os(ROOT) else { return Ok(()) };
    let root = Path::new(&root);
    let part = std::env::var(PART)?;
    let done = match part.as_str() {
        "holds" => holding(root, |_| says(HELD).and_then(|()| io::stdin().read_to_end(&mut Vec::new())).is_ok()),
        "builds" => holding(root, |say| {
            started("lingers", root).is_ok_and(|mut program| ran(program.stdout(Stdio::inherit()), root, USUAL, say))
        }),
        "alternates" => alternating(root),
        "nests" => nested(root),
        _ => return Ok(lingering(root)?),
    };
    assert_eq!(done, crate::Heard { green: true, said: done.said.clone() });
    Ok(())
}

#[test]
fn the_turn_of_a_run_that_is_killed_is_free_at_once_and_its_record_holds_nobody_up() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let mut holder = started("holds", root)?.spawn()?;
    heard_from(&mut holder, HELD)?;
    let record = fs::read_to_string(turns::record(root)?)?;
    assert_eq!(turns::Holder::read(&record).map(|named| named.process), Some(holder.id()));
    assert!(!free(root)?);
    holder.kill()?;
    holder.wait()?;
    assert!(free(root)?);
    assert_eq!(fs::read_to_string(turns::record(root)?)?, record);
    assert_eq!(holding(root, |_| true), pass(&[]));
    assert!(!turns::record(root)?.exists());
    Ok(())
}

struct Letting<'a> {
    root: &'a Path,
    leash: RefCell<Option<fs::File>>,
}

impl Clock for Letting<'_> {
    fn now(&self) -> Duration {
        START
    }

    fn rest(&self, _span: Duration) {
        drop(self.leash.take());
        let ended =
            || beside_the_record(self.root, "started").and_then(|file| whole(&file)).is_ok_and(|held| held.is_some());
        let _within = (0..TRIES).any(|_| {
            Wall.rest(Duration::from_millis(1));
            ended()
        });
    }
}

#[test]
fn a_program_that_outlives_the_killed_run_that_started_it_keeps_the_next_run_waiting_until_it_ends() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let leash = fs::File::create(root.join(LEASH))?;
    leash.lock()?;
    let mut builder = started("builds", root)?.spawn()?;
    heard_from(&mut builder, LINGERS)?;
    builder.kill()?;
    builder.wait()?;
    assert!(free(root)?);
    let left = format!(
        "waiting up to 40 min for the turn of this repository, held by the programs that `cargo xtask gate tests` in \
         {} (process {}, which was ended) left running",
        root.display(),
        builder.id()
    );
    let clock = Letting { root, leash: RefCell::new(Some(leash)) };
    let asked = Asked { root, run: "gate tests", clock: &clock, above: None };
    assert_eq!(heard(|say| turns::alone(&asked, say, |_| true)), pass(&[left.as_str()]));
    Ok(())
}

#[test]
fn runs_that_start_together_go_one_at_a_time() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let runs = (0..TOGETHER).map(|_| started("alternates", root)?.stdout(Stdio::null()).spawn());
    let mut ended = Vec::new();
    for mut run in runs.collect::<io::Result<Vec<Child>>>()? {
        ended.push(run.wait()?.success());
    }
    assert_eq!(ended, [true; TOGETHER]);
    assert_eq!((turns::record(root)?.exists(), free(root)?), (false, true));
    Ok(())
}

#[test]
fn a_program_that_cannot_be_given_a_hold_on_the_turn_is_not_started() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let selection = Selection { files: vec!["src/lib.rs".to_owned()], pattern: "one".to_owned(), alone: false };
    let started = beside_the_record(root, "started")?;
    let mut lost = Ok(());
    let (mut mutated, mut built) = (String::new(), String::new());
    let refused = holding(root, |say| {
        lost = fs::remove_file(&started);
        mutated = failure(mutate(root, None, &selection));
        built = failure(handed(root, None));
        ran(Command::new("cargo").args(["new", "--quiet", "traced"]), root, USUAL, say)
    });
    lost?;
    let why = failure(fs::File::open(&started));
    assert_eq!(refused, fail(&[format!("cargo did not start: {why}").as_str()]));
    assert_eq!([mutated, built], [why.clone(), why]);
    assert!(!root.join("traced").exists());
    Ok(())
}

#[test]
fn the_mutation_run_is_given_the_turn_of_the_run_that_starts_it_and_none_without_one() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let selection = Selection { files: Vec::new(), pattern: "one".to_owned(), alone: false };
    let told = || -> io::Result<Option<String>> {
        let command = mutating(root, &selection, &[])?;
        let said = command.get_envs().find(|(name, _)| *name == "SIFT_GATE_TURN").and_then(|(_, value)| value);
        Ok(said.map(|said| said.to_string_lossy().into_owned()))
    };
    let mut within = Ok(None);
    assert_eq!(
        holding(root, |_| {
            within = told();
            true
        }),
        pass(&[])
    );
    let own = format!("{} {} {}", std::process::id(), START.as_secs(), turns::record(root)?.display());
    assert_eq!((within?, told()?), (Some(own), None));
    Ok(())
}

#[test]
fn a_run_that_a_step_starts_goes_ahead_under_the_run_that_waits_for_it() -> Tested {
    let folder = repository()?;
    let root = folder.path();
    let nested = holding(root, |say| {
        started("nests", root).is_ok_and(|mut program| ran(program.stdout(Stdio::null()), root, USUAL, say))
    });
    assert_eq!(nested, pass(&[]));
    Ok(())
}

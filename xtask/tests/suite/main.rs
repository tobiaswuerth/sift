mod advisories;
mod api;
mod reasons;
mod hazards_forms;
mod attributed;
mod approved;
mod bans;
mod binary;
mod children;
mod comments;
mod attendance;
mod audits;
mod blanks;
mod bounds;
mod configs;
mod coverage;
mod debt;
mod docnames;
mod complexity;
mod duplicates;
mod excused;
mod expectations;
mod features;
mod fixture;
mod folders;
mod grounds;
mod guard;
mod guard_forms;
mod guard_named;
mod guard_reading;
mod guard_after;
mod guard_beside;
mod guard_events;
mod guard_unlooked;
mod guard_room;
mod states;
mod guard_scripts;
mod guard_tongues;
mod guard_bodies;
mod guard_everyday;
mod guard_worktrees;
mod hostile;
mod hostile_texts;
mod links;
mod hooks;
mod hooked;
mod globals;
mod hatches;
mod hazards;
mod keepers;
mod holds;
mod lapses;
mod latin;
mod layers;
mod layout;
mod leaving;
mod ledger;
mod manifests;
mod methods;
mod names;
mod paths;
mod plan;
mod planted;
mod posted;
mod machines;
mod private;
mod pushes;
mod pushes_many;
mod commits;
mod proof;
mod tries;
mod mutations;
mod survivors;
mod platform;
mod selection;
mod ratchet;
mod reaches;
mod reserved;
mod levels;
mod limits;
mod linux;
mod lookups;
mod running;
mod seal;
mod seeded;
mod shapes;
mod staged;
mod stamp;
mod sizes;
mod encoding;
mod sources;
mod steps;
mod outside;
mod structure;
mod surfaces;
mod times;
mod syntax;
mod tools;
mod trials;
mod turns;
mod vetting;
mod turns_between;
mod turns_waited;
mod walks;
mod unrun;
mod verdict;
mod waits;
mod notices;
mod census;
mod catalog;
mod origins;
mod exemptions;
mod supply;
mod package;
mod parcel;
mod packing;
mod compilers;
mod leaks;
mod adopting;
mod attesting;
mod unused;

use std::cell::{Cell, RefCell};
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use xtask::children::REPOSITORY_NAMING;
use xtask::sources::Source;
use xtask::structure::Lists;
use xtask::syntax::Parsed;
use xtask::turns::Clock;

type Tested = Result<(), Box<dyn std::error::Error>>;

const UNLISTED: Lists<'static> = Lists {
    hazards: &[],
    model_hazards: &[],
    globals: &[],
    unbounded: &[],
    talk_bounds: &[],
    model_bounds: &[],
    sync_bounds: &[],
    unbounded_above: &[],
    sized: &[],
    excused: &[],
};

fn source(path: &str, text: &str) -> Source {
    Source { path: path.to_owned(), lines: text.lines().map(str::to_owned).collect() }
}

struct Unreadable {
    held: Option<fs::File>,
}

impl Unreadable {
    const fn held(&self) -> bool {
        self.held.is_some()
    }
}

#[cfg(windows)]
fn unreadable(path: &Path) -> io::Result<Unreadable> {
    use std::os::windows::fs::OpenOptionsExt;
    Ok(Unreadable { held: Some(fs::OpenOptions::new().read(true).share_mode(0).open(path)?) })
}

#[cfg(unix)]
fn unreadable(path: &Path) -> io::Result<Unreadable> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o000))?;
    Ok(Unreadable { held: None })
}

const NO_SETTINGS: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

fn git(root: &Path) -> Command {
    let mut command = Command::new("git");
    command.current_dir(root);
    for variable in REPOSITORY_NAMING {
        command.env_remove(variable);
    }
    command.env("GIT_CONFIG_GLOBAL", NO_SETTINGS).env("GIT_CONFIG_NOSYSTEM", "1");
    command
}

fn repository(root: &Path) -> io::Result<()> {
    let status = git(root).args(["init", "-q"]).status()?;
    if status.success() { Ok(()) } else { Err(io::Error::other("git init failed")) }
}

fn snapshot(root: &Path) -> io::Result<()> {
    if !root.join(".git").exists() {
        repository(root)?;
    }
    let made = ["-c", "user.name=Ada", "-c", "user.email=ada@example.org", "-c", "core.hooksPath=none", "commit"];
    let steps: [&[&str]; 2] =
        [&["add", "--all", "."], &[&made[..], &["--quiet", "--allow-empty", "--message", "as it stands"]].concat()];
    for step in steps {
        if !git(root).args(step).status()?.success() {
            return Err(io::Error::other("the tree could not be committed"));
        }
    }
    Ok(())
}

const LONG_AGO: Duration = Duration::from_hours(400_000);

static JUDGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();

fn judge() -> String {
    let hashed = || std::env::current_exe().and_then(|program| xtask::stamp::judging(&program));
    JUDGE.get_or_init(|| hashed().unwrap_or_default()).clone()
}

fn dated(file: &Path, since: Duration) -> io::Result<()> {
    let at = std::time::UNIX_EPOCH.checked_add(since).unwrap_or(std::time::UNIX_EPOCH);
    fs::File::options().append(true).open(file)?.set_modified(at)
}

fn aged(file: &Path) -> io::Result<()> {
    dated(file, LONG_AGO)
}

fn built_later(file: &Path) -> io::Result<()> {
    dated(file, LONG_AGO.saturating_add(Duration::from_hours(1)))
}

const START: Duration = Duration::from_hours(500_000);

struct Still;

impl Clock for Still {
    fn now(&self) -> Duration {
        START
    }

    fn rest(&self, _span: Duration) {}
}

struct Freed {
    after: u32,
    lock: fs::File,
}

struct Ticking {
    at: Cell<Duration>,
    rests: Cell<u32>,
    freed: RefCell<Option<Freed>>,
}

impl Ticking {
    const fn started() -> Self {
        Self { at: Cell::new(START), rests: Cell::new(0), freed: RefCell::new(None) }
    }

    const fn freeing(after: u32, lock: fs::File) -> Self {
        Self { at: Cell::new(START), rests: Cell::new(0), freed: RefCell::new(Some(Freed { after, lock })) }
    }
}

impl Clock for Ticking {
    fn now(&self) -> Duration {
        self.at.get()
    }

    fn rest(&self, span: Duration) {
        self.at.set(self.at.get().saturating_add(span));
        self.rests.set(self.rests.get().saturating_add(1));
        let due = self.freed.borrow().as_ref().is_some_and(|freed| freed.after == self.rests.get());
        if due {
            drop(self.freed.borrow_mut().take().map(|freed| freed.lock));
        }
    }
}

fn put(root: &Path, path: &str, text: &str) -> io::Result<()> {
    let at = root.join(path);
    fs::create_dir_all(at.parent().unwrap_or(root))?;
    fs::write(at, text)
}

fn parsed_faults(sources: &[Source], check: fn(&[Parsed<'_>]) -> Vec<String>) -> Vec<String> {
    let trees = xtask::syntax::parse(sources);
    check(&trees.parsed)
}

fn failure<T>(result: io::Result<T>) -> String {
    result.err().map_or_else(String::new, |error| error.to_string())
}

fn real_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap_or_else(|| Path::new("."))
}

fn heard(act: impl FnOnce(&mut dyn FnMut(&str)) -> bool) -> Heard {
    let mut said = Vec::new();
    let green = act(&mut |text| said.push(text.to_owned()));
    Heard { green, said }
}

#[derive(Debug, PartialEq, Eq)]
struct Heard {
    green: bool,
    said: Vec<String>,
}

fn owned(said: &[&str]) -> Vec<String> {
    said.iter().map(|text| (*text).to_owned()).collect()
}

fn pass(said: &[&str]) -> Heard {
    Heard { green: true, said: owned(said) }
}

fn fail(said: &[&str]) -> Heard {
    Heard { green: false, said: owned(said) }
}

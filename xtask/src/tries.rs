use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::excused::{self, Excused};
use crate::mutations::{self, Fate, Mutation, Selection};
use crate::seal;
use crate::turns::{Clock, Wall};

pub const MOVED_BENEATH: &str = "the tree changed while its mutants ran, so nothing of this part is recorded: let the tree \
                         rest and run again";
const LAGGED: &str = "mutants met no test that failed, only tests that ran out of time, leaked or were not started, \
                      which a crowded machine does too: they are tried again one at a time";
const COPIES_STAY: &str = "what an earlier run left in the folder of the copies stays for now and costs room only";
const COPIES_LEFT: &str = "the copies of this run stay until the next one clears them";
const TREE_READ: &str = "the tree whose mutants run";
const CAUGHT: i32 = 0;
const MISSED: i32 = 2;
const TIMED_OUT: i32 = 3;
const UNSOUND: i32 = 4;

pub enum Halt {
    Part,
    Run,
}

pub struct Tool<'a> {
    pub root: &'a Path,
    pub list: &'a dyn Fn(&Path, &[String]) -> io::Result<String>,
    pub mutate: &'a dyn Fn(&Path, &Selection) -> io::Result<i32>,
    pub print: &'a dyn Fn(&Path) -> io::Result<String>,
    pub excused: &'a [Excused],
    pub clock: &'a dyn Clock,
}

impl<'a> Tool<'a> {
    #[must_use]
    pub fn installed(root: &'a Path) -> Self {
        Self {
            root,
            list: &mutations::listing,
            mutate: &mutations::cargo_mutants,
            print: &seal::files_print,
            excused: excused::EXCUSED,
            clock: &Wall,
        }
    }
}

pub fn readable<T>(read: io::Result<T>, what: &str, say: &mut dyn FnMut(&str)) -> Option<T> {
    match read {
        Ok(value) => Some(value),
        Err(error) => {
            say(&format!("{what} cannot be read: {error}"));
            None
        }
    }
}

pub fn printed(tool: &Tool<'_>, say: &mut dyn FnMut(&str)) -> Option<String> {
    readable((tool.print)(tool.root), TREE_READ, say)
}

fn sweep(tool: &Tool<'_>, left: &str, say: &mut dyn FnMut(&str)) {
    if let Err(error) = mutations::clear_copies(tool.root) {
        say(&format!("{left}: {error}"));
    }
}

fn reported(tool: &Tool<'_>, selection: &Selection, say: &mut dyn FnMut(&str)) -> Option<BTreeMap<String, Fate>> {
    sweep(tool, COPIES_STAY, say);
    let ran = mutations::make_room(tool.root).and_then(|()| {
        let ran = (tool.mutate)(tool.root, selection);
        sweep(tool, COPIES_LEFT, say);
        ran
    });
    match ran {
        Ok(CAUGHT | MISSED | TIMED_OUT) => {
            return readable(mutations::fates(tool.root), "the report of the mutants", say);
        }
        Ok(UNSOUND) => say("the tests fail before anything is mutated: make them pass first"),
        Ok(code) => say(&format!("cargo mutants ended with code {code}")),
        Err(error) => say(&format!("cargo mutants did not run: {error}")),
    }
    None
}

fn decided(tool: &Tool<'_>, found: &[Mutation<'_>], say: &mut dyn FnMut(&str)) -> Option<BTreeMap<String, Fate>> {
    if found.is_empty() {
        return Some(BTreeMap::new());
    }
    let mut fates = reported(tool, &mutations::selection(found), say)?;
    let unsure = |one: &&Mutation<'_>| matches!(fates.get(one.line()), Some(Fate::Lagged | Fate::Unstarted));
    let lagged: Vec<&Mutation<'_>> = found.iter().filter(unsure).collect();
    if lagged.is_empty() {
        return Some(fates);
    }
    say(&format!("{} {LAGGED}", lagged.len()));
    let alone = Selection { alone: true, ..mutations::selection(lagged.iter().copied()) };
    let again = reported(tool, &alone, say)?;
    for one in lagged {
        let fate = again.get(one.line()).copied().unwrap_or(Fate::Untried);
        let settled = match fate {
            Fate::Lagged => Fate::Caught,
            Fate::Unstarted => Fate::Untried,
            Fate::Caught | Fate::Survived | Fate::Refused | Fate::Unbuilt | Fate::Untried => fate,
        };
        fates.insert(one.line().to_owned(), settled);
    }
    Some(fates)
}

pub fn tried(
    tool: &Tool<'_>,
    found: &[Mutation<'_>],
    before: &str,
    say: &mut dyn FnMut(&str),
) -> Result<BTreeMap<String, Fate>, Halt> {
    let fates = decided(tool, found, say);
    if printed(tool, say).ok_or(Halt::Run)? == before {
        return fates.ok_or(Halt::Part);
    }
    say(MOVED_BENEATH);
    Err(Halt::Run)
}

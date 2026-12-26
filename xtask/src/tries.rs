use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::excused::{self, Excused};
use crate::mutations::{self, Fate, Mutation, Selection};
use crate::seal;
use crate::turns::{Clock, Wall};

pub const MOVED_BENEATH: &str = "the tree changed while its mutants ran, so nothing of this part is recorded: let the tree \
                         rest and run again";
const LAGGED: &str = "mutants met only tests that ran out of time, which a crowded machine does too: they are tried \
                      again one at a time";
const TREE_READ: &str = "the tree whose mutants run";
const CAUGHT: i32 = 0;
const MISSED: i32 = 2;
const TIMED_OUT: i32 = 3;
const UNSOUND: i32 = 4;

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

fn reported(tool: &Tool<'_>, selection: &Selection, say: &mut dyn FnMut(&str)) -> Option<BTreeMap<String, Fate>> {
    match (tool.mutate)(tool.root, selection) {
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
    let lagged: Vec<&Mutation<'_>> = found.iter().filter(|one| fates.get(one.line()) == Some(&Fate::Lagged)).collect();
    if lagged.is_empty() {
        return Some(fates);
    }
    say(&format!("{} {LAGGED}", lagged.len()));
    let alone = Selection { alone: true, ..mutations::selection(lagged.iter().copied()) };
    let again = reported(tool, &alone, say)?;
    fates.extend(lagged.iter().map(|one| (one.line().to_owned(), Fate::Untried)));
    let hung = |fate: Fate| if fate == Fate::Lagged { Fate::Caught } else { fate };
    fates.extend(again.into_iter().map(|(line, fate)| (line, hung(fate))));
    Some(fates)
}

pub fn tried(
    tool: &Tool<'_>,
    found: &[Mutation<'_>],
    before: &str,
    say: &mut dyn FnMut(&str),
) -> Option<BTreeMap<String, Fate>> {
    let fates = decided(tool, found, say)?;
    if printed(tool, say)? == before {
        return Some(fates);
    }
    say(MOVED_BENEATH);
    None
}

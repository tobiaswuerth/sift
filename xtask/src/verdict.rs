use std::collections::BTreeSet;
use std::io;
use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::thread::{Builder, available_parallelism, scope};

use crate::attendance::attended;
use crate::coverage::{
    CUT_SHORT, Export, LCOV, Lines, STRUCTURED, Tools, empty, executables, exported, fold, gaps, grouped, join, merge,
    narrowing, open,
};
use crate::processes::told;
use crate::ratchet;
use crate::sources::Source;
use crate::unrun::unrun;

const SPLIT: &str = "splits";
const WHOLE: &str = "whole";
const MOST_HANDS: usize = 8;
const MOST_NAMED: usize = 10;
pub const INCOMPLETE: &str =
    "this run lost measures, so it judges no line: run the step again, and look for the cause where it comes back";
const UNMEASURED: &str = "no coverage data found";
const HAND_LOST: &str = "a thread that read the profiles ended early";

pub struct Measurement<'a> {
    pub root: &'a Path,
    pub folder: &'a Path,
    pub packages: &'a [&'a str],
    pub tests: &'a [String],
}

struct Survey<'a> {
    root: &'a Path,
    work: &'a Path,
    tools: &'a Tools,
    objects: &'a [PathBuf],
    packages: &'a [&'a str],
}

struct Reading {
    merged: PathBuf,
    whole: Vec<PathBuf>,
    entered: BTreeSet<String>,
    attended: BTreeSet<String>,
}

struct Narrowed<'a> {
    files: &'a BTreeSet<String>,
    list: PathBuf,
}

#[must_use]
pub fn covered(measurement: &Measurement<'_>, say: &mut dyn FnMut(&str)) -> bool {
    judged(measurement, say).unwrap_or_else(|error| {
        say(&error.to_string());
        false
    })
}

fn judged(measurement: &Measurement<'_>, say: &mut dyn FnMut(&str)) -> io::Result<bool> {
    let Measurement { root, folder, packages, tests } = *measurement;
    let at = folder.display();
    let groups = grouped(folder)
        .map_err(|error| io::Error::other(format!("the profiles under {at} cannot be listed: {error}")))?;
    if groups.is_empty() {
        return Err(io::Error::other(format!("the tests wrote no profile under {at}: there is nothing to measure")));
    }
    let Some(tools) = Tools::found(say) else { return Ok(false) };
    let objects = executables(folder)
        .map_err(|error| io::Error::other(format!("the programs under {at} cannot be listed: {error}")))?;
    if objects.is_empty() {
        return Err(io::Error::other(format!("no program lies under {at} to read the profiles against")));
    }
    let work = folder.join(SPLIT);
    empty(&work).map_err(|error| io::Error::other(format!("{} cannot be made: {error}", work.display())))?;
    let survey = Survey { root, work: &work, tools: &tools, objects: &objects, packages };
    let mut lines = Lines::new();
    let mut readings = Vec::new();
    for (key, files) in groups {
        readings.push(survey.read(&key, files, &mut lines, say)?);
    }
    if !told(&unmeasured(measurement, &lines), say) || !attended_all(&readings, tests, say) {
        return Ok(false);
    }
    survey.read_apart(&readings, &mut lines)?;
    if told(&gaps(&lines), say) {
        return Ok(true);
    }
    told(&survey.unrun(&readings, &lines)?, say);
    Ok(false)
}

fn unmeasured(measurement: &Measurement<'_>, lines: &Lines) -> Vec<String> {
    let package = |path: &String| ratchet::name(&Source { path: path.clone(), lines: Vec::new() }.package());
    let known: BTreeSet<String> = lines.keys().map(package).collect();
    let named = measurement.packages.iter().map(|folder| ratchet::name(folder));
    let tested = measurement.tests.iter().filter_map(|test| test.split_once("::").map(|(name, _)| name.to_owned()));
    let asked: BTreeSet<String> = named.chain(tested).collect();
    let under = measurement.root.display();
    let fault =
        |name| format!("no line of {name} was measured: no program of this run holds a file of it under {under}");
    asked.difference(&known).map(fault).collect()
}

fn attended_all(readings: &[Reading], tests: &[String], say: &mut dyn FnMut(&str)) -> bool {
    let lost: Vec<&String> =
        tests.iter().filter(|test| !readings.iter().any(|reading| reading.attended.contains(*test))).collect();
    for test in lost.iter().take(MOST_NAMED) {
        say(&format!("{test} passed, and nothing that it ran was measured"));
    }
    let more = lost.len().saturating_sub(MOST_NAMED);
    if more > 0 {
        say(&format!("and nothing that {more} more tests ran was measured"));
    }
    if !lost.is_empty() {
        say(INCOMPLETE);
    }
    lost.is_empty()
}

fn shared<Item: Sync, Made: Send>(
    items: &[Item],
    make: &(dyn Fn(&Item) -> io::Result<Made> + Sync),
) -> io::Result<Vec<Made>> {
    let hands = available_parallelism().map_or(1, NonZero::get).min(MOST_HANDS);
    let share = items.len().div_ceil(hands).max(1);
    scope(|scope| {
        let mut started = Vec::new();
        for part in items.chunks(share) {
            let work = move || part.iter().map(make).collect::<io::Result<Vec<Made>>>();
            started.push(Builder::new().spawn_scoped(scope, work)?);
        }
        let mut all = Vec::new();
        for hand in started {
            all.extend(hand.join().unwrap_or_else(|_| Err(io::Error::other(HAND_LOST)))?);
        }
        Ok(all)
    })
}

impl Survey<'_> {
    fn read(
        &self,
        key: &str,
        files: Vec<PathBuf>,
        lines: &mut Lines,
        say: &mut dyn FnMut(&str),
    ) -> io::Result<Reading> {
        let merged = self.work.join(format!("{key}.profdata"));
        let cut = merge(self.tools, &files, &merged)?;
        for path in &cut {
            say(&format!("{path} {CUT_SHORT}"));
        }
        let whole = files.into_iter().filter(|file| !cut.contains(&file.display().to_string())).collect();
        let export = Export { format: LCOV, profdata: &merged, objects: self.objects, narrowed: None };
        let text = exported(self.tools, &export)?;
        let entered = fold(lines, &text, self.root, self.packages);
        Ok(Reading { attended: attended(&text, self.root), merged, whole, entered })
    }

    fn read_apart(&self, readings: &[Reading], lines: &mut Lines) -> io::Result<()> {
        for reading in readings {
            let files: BTreeSet<String> = open(lines).intersection(&reading.entered).cloned().collect();
            if files.is_empty() {
                continue;
            }
            let narrowed = Narrowed { list: narrowing(&reading.merged, self.root, &files)?, files: &files };
            let Some(object) = self.own(reading, &narrowed)? else { continue };
            let alone = shared(&reading.whole, &|profile| self.alone(profile, object, &narrowed))?;
            for ran in &alone {
                join(lines, ran);
            }
        }
        Ok(())
    }

    fn own(&self, reading: &Reading, narrowed: &Narrowed<'_>) -> io::Result<Option<&PathBuf>> {
        let sizes = shared(self.objects, &|object| {
            let ran = match self.within(&reading.merged, object, narrowed) {
                Err(error) if error.to_string().contains(UNMEASURED) => return Ok(0),
                read => read?,
            };
            Ok(ran.values().flat_map(|entries| entries.values()).filter(|ran| **ran).count())
        })?;
        Ok(self.objects.iter().zip(sizes).max_by_key(|(_, size)| *size).map(|(object, _)| object))
    }

    fn within(&self, profdata: &Path, object: &PathBuf, narrowed: &Narrowed<'_>) -> io::Result<Lines> {
        let objects = std::slice::from_ref(object);
        let export = Export { format: LCOV, profdata, objects, narrowed: Some(&narrowed.list) };
        let mut ran = Lines::new();
        fold(&mut ran, &exported(self.tools, &export)?, self.root, self.packages);
        ran.retain(|path, _| narrowed.files.contains(path));
        Ok(ran)
    }

    fn alone(&self, profile: &Path, object: &PathBuf, narrowed: &Narrowed<'_>) -> io::Result<Lines> {
        let profdata = self.work.join(profile.file_stem().unwrap_or_default()).with_extension("profdata");
        merge(self.tools, &[profile.to_path_buf()], &profdata)?;
        self.within(&profdata, object, narrowed)
    }

    fn unrun(&self, readings: &[Reading], lines: &Lines) -> io::Result<Vec<String>> {
        let all: Vec<PathBuf> = readings.iter().map(|reading| reading.merged.clone()).collect();
        let whole = self.work.join(WHOLE).with_extension("profdata");
        merge(self.tools, &all, &whole)?;
        let list = narrowing(&whole, self.root, &open(lines))?;
        let export = Export { format: STRUCTURED, profdata: &whole, objects: self.objects, narrowed: Some(&list) };
        Ok(unrun(&exported(self.tools, &export)?, self.root, lines))
    }
}

use std::collections::{BTreeSet, HashSet};

use sift_core::hash::ContentHash;
use sift_index::snapshot::Snapshot;
use sift_store::catalog::{Entry, Stamp, State};
use sift_store::failure::Failure;
use sift_store::hold_changes::HoldChanges;
use sift_store::holds::{HeldPath, holders, holds_inside};

use crate::changes::Round;
use crate::claims::{Claimed, Mishap};
use crate::done::Done;
use crate::held_here::HeldHere;
use crate::holding::note_hold;
use crate::report::Shortfall;
use crate::rows_noted::RowsNoted;
use crate::run::Run;
use crate::standing::{Settled, failed, leave_unheld, settled, unsettled};
use crate::within::{file_of, inside_file, of_record};

#[derive(Default)]
pub(crate) struct Entrants {
    pub(crate) rows: Vec<Entry>,
    pub(crate) holds: HoldChanges,
    pub(crate) held: Vec<HeldPath>,
    pub(crate) awaiting: bool,
}

enum Entered {
    Now(Entry),
    Later { entry: Entry, content: ContentHash },
    Refused { entry: Entry, stamp: Stamp, mishap: Mishap },
    WithoutRoom { entry: Entry, short: Shortfall },
}

fn unseen(run: &Run) -> Result<Vec<Entry>, Failure> {
    let mut gone = Vec::new();
    run.begun_with().catalog().walk(run.collection.bulk(), "", &mut |seen| {
        if !run.spared.keeps(&seen.entry) && !run.marked(&seen) {
            gone.push(Entry { path: seen.entry.path, state: State::Gone });
        }
        true
    })?;
    Ok(gone)
}

fn entered(run: &Run, entry: Entry, fresh: &HashSet<ContentHash>) -> Entered {
    let Some(content) = entry.state.content().copied().filter(|content| !fresh.contains(content)) else {
        return Entered::Now(entry);
    };
    match (run.claims.of(&content), entry.state.stamp()) {
        (Claimed::Pending, _) => Entered::Later { entry, content },
        (Claimed::WithoutRoom(short), _) => Entered::WithoutRoom { entry, short },
        (Claimed::Failed(mishap), Some(stamp)) => Entered::Refused { entry, stamp, mishap },
        (Claimed::Never | Claimed::Failed(_), _) => Entered::Now(entry),
    }
}

fn arrived(run: &Run, done: &mut Done, round: Round) -> Result<RowsNoted, Failure> {
    let mut entries = std::mem::take(&mut done.entries);
    if round == Round::Final {
        for file in std::mem::take(&mut done.finals) {
            let Settled { file, refused } = settled(run, file, None);
            entries.note(file);
            entries.extend(refused);
        }
        entries.extend(unseen(run)?);
    }
    Ok(entries)
}

struct EntrantSorting<'a> {
    run: &'a Run,
    before: &'a Snapshot,
    held_here: HeldHere<'a>,
    entrants: Entrants,
}

impl EntrantSorting<'_> {
    fn whole(&self, fresh: &HashSet<ContentHash>) -> Result<Vec<Entry>, Failure> {
        let (run, io, mut whole) = (self.run, self.run.collection.working(), Vec::new());
        let contents: BTreeSet<&ContentHash> =
            fresh.iter().filter(|_| self.before.manifest().listed.documents > 0).collect();
        for content in contents {
            let holders = holders(io, self.before.holds(), content)?;
            whole.extend(holders.into_iter().filter(|held| run.held_paths.is_held(&held.path)).map(HeldPath::entry));
        }
        Ok(whole)
    }

    fn hold(&mut self, entry: &Entry, content: ContentHash) -> Result<bool, Failure> {
        let Self { run, before, held_here, entrants } = self;
        let Some(held) = HeldPath::of(entry) else { return Ok(false) };
        if !held_here.holds(&content)? {
            return Ok(false);
        }
        let io = run.collection.working();
        let coming = entrants.holds.paths().contains_key(&entry.path);
        if coming || before.holds().get(io, &entry.path)?.as_ref() != Some(&held) {
            entrants.holds.hold_path(held.clone());
        }
        entrants.held.push(held);
        Ok(true)
    }

    fn forsake(&mut self) -> Result<(), Failure> {
        let (run, mut unmet) = (self.run, Vec::new());
        self.before.holds().paths(run.collection.bulk(), &mut |held| {
            unmet.extend(Some(held).filter(|held| !run.held_paths.was_listed(&held.path)));
            Ok(true)
        })?;
        for held in unmet {
            let (path, content) = (held.path.clone(), held.content);
            if !run.spared.keeps(&held.entry()) {
                self.entrants.holds.release(path);
            } else if let Some(reading) = &run.reading {
                note_hold(run, reading, content);
            }
        }
        Ok(())
    }

    fn sort(
        &mut self,
        entries: Vec<Entry>,
        fresh: &HashSet<ContentHash>,
        done: &mut Done,
    ) -> Result<Vec<Entry>, Failure> {
        let (run, mut now) = (self.run, Vec::new());
        for entry in entries {
            match entered(run, entry, fresh) {
                Entered::Now(entry) => now.push(entry),
                Entered::Later { entry, content } => {
                    let held = self.hold(&entry, content)?;
                    self.entrants.awaiting |= !held;
                    done.entries.extend((!held).then_some(entry));
                }
                Entered::WithoutRoom { entry, short } => {
                    doubt_container(done, &entry);
                    leave_unheld(run, &entry.path, &short);
                }
                Entered::Refused { entry, stamp, mishap } => {
                    doubt_if_passing(done, &entry, &mishap);
                    now.extend(failed(run, entry.path, stamp, mishap));
                }
            }
        }
        Ok(now)
    }
}

pub(crate) fn entrants(
    run: &Run,
    before: &Snapshot,
    fresh: &HashSet<ContentHash>,
    round: Round,
    done: &mut Done,
) -> Result<Entrants, Failure> {
    let batches = std::mem::take(&mut done.holds);
    let written_since = batches.iter().flat_map(|batch| batch.pages.keys().copied()).collect();
    let mut sorting = EntrantSorting {
        run,
        before,
        held_here: HeldHere { run, before, written_since },
        entrants: Entrants::default(),
    };
    for batch in batches {
        sorting.entrants.holds.adopt(batch);
    }
    if round == Round::Final {
        sorting.forsake()?;
    }
    let mut now = RowsNoted::default();
    now.extend(sorting.whole(fresh)?);
    let arrived: Vec<Entry> = arrived(run, done, round)?.into_rows().collect();
    let moved: BTreeSet<&str> = now.iter().chain(&arrived).map(file_of).collect();
    let kept = moved.into_iter().filter_map(|file| done.containers.remove(file)).collect::<Vec<Entry>>();
    now.extend(kept.into_iter().chain(sorting.sort(arrived, fresh, done)?));
    let mut entrants = sorting.entrants;
    entrants.rows = rows(run, before, now, &entrants, done)?;
    Ok(entrants)
}

fn doubt_if_passing(done: &mut Done, entry: &Entry, mishap: &Mishap) {
    if mishap.passing {
        doubt_container(done, entry);
    }
}

fn doubt_container(done: &mut Done, entry: &Entry) {
    if of_record(entry) {
        done.doubted.insert(file_of(entry).to_owned());
    }
}

struct Unentered<'a> {
    run: &'a Run,
    before: &'a Snapshot,
    holds: &'a HoldChanges,
    files: HashSet<String>,
    entering: HashSet<String>,
    held: HashSet<&'a str>,
}

impl Unentered<'_> {
    fn inside(&self, file: &str) -> Result<bool, Failure> {
        if self.files.contains(file) {
            return Ok(true);
        }
        let run = self.run;
        let nests =
            run.plan.converter.as_ref().and_then(|converter| converter.kind(file)).is_some_and(|kind| kind.nests);
        if !nests || run.reading.is_none() {
            return Ok(false);
        }
        let prefix = inside_file(file);
        let coming = self.holds.paths().range(prefix.clone()..).take_while(|(path, _)| path.starts_with(&prefix));
        if coming.into_iter().any(|(_, held)| held.is_some()) {
            return Ok(true);
        }
        let stands = |path: &str| self.held.contains(path) || run.held_paths.is_held(path);
        let stays = &mut |path: &str| stands(path) && !self.entering.contains(path);
        holds_inside(run.collection.working(), self.before.holds(), file, stays)
    }
}

fn rows(
    run: &Run,
    before: &Snapshot,
    now: RowsNoted,
    entrants: &Entrants,
    done: &mut Done,
) -> Result<Vec<Entry>, Failure> {
    let Done { entries, containers, doubted, .. } = done;
    let Entrants { holds, held, .. } = entrants;
    let held = held.iter().map(|held| held.path.as_str()).collect();
    let files = entries.iter().map(|entry| file_of(entry).to_owned()).collect();
    let entering = now.iter().filter(|entry| of_record(entry)).map(|entry| entry.path.clone()).collect();
    let unentered = Unentered { run, before, holds, files, entering, held };
    let mut rows = Vec::new();
    for entry in now.into_rows() {
        if !of_record(&entry) && unentered.inside(&entry.path)? {
            let known = before.catalog().get(run.collection.working(), &entry.path)?;
            rows.extend(Some(unsettled(entry.clone())).filter(|row| known.as_ref() != Some(row)));
            containers.insert(entry.path.clone(), entry);
        } else {
            rows.push(if doubted.contains(&entry.path) { unsettled(entry) } else { entry });
        }
    }
    Ok(rows)
}

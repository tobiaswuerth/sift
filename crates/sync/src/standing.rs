use sift_store::catalog::{Entry, Position, Stamp, State, Trial};
use sift_store::failure::Failure;

use crate::claims::Mishap;
use crate::report::Shortfall;
use crate::run::{Run, anything_met, checked, located, path_held};
use crate::trials::{raised, stands};
use crate::within::{RECORD, below, file_of, inside_file};
use crate::work::FetchKind;

const STAYS: &str = "; what an earlier sync read of it is still found";
const UNLISTED: &str = "its folder could not be listed, so nothing was changed among its documents";
const BARED: &str = "its folder holds no file any more, so nothing was changed among its documents";
const WAY_BACK: &str = "bring its files back and sync again (a drive that is not connected can leave an empty folder), or run `sift remove` if they are meant to be gone";

#[derive(Clone, Copy)]
pub(crate) enum Sort {
    File,
    Record,
}

pub(crate) struct Unchanged {
    pub(crate) documents: u64,
    pub(crate) refused: Option<String>,
}

pub(crate) fn unchanged(run: &Run, sort: Sort, entry: &Entry) -> Unchanged {
    let own = u64::from(entry.state.content().is_some());
    match (&entry.state, sort) {
        (State::Failed { reason, .. }, _) => Unchanged { documents: 0, refused: Some(reason.clone()) },
        (_, Sort::File) => Unchanged { documents: own, refused: None },
        (_, Sort::Record) => {
            let within = within(run, &entry.path);
            Unchanged { documents: within.documents.saturating_add(own), ..within }
        }
    }
}

fn walk_under(run: &Run, prefix: &str, visit: &mut dyn FnMut(Position) -> bool) {
    let walk = run
        .begun_with()
        .catalog()
        .walk(run.collection.bulk(), prefix, &mut |seen| seen.entry.path.starts_with(prefix) && visit(seen));
    checked(run, walk, ());
}

fn walk_inside(run: &Run, path: &str, visit: &mut dyn FnMut(Position) -> bool) {
    walk_under(run, &inside_file(path), &mut |seen| file_of(&seen.entry) != path || visit(seen));
}

fn within(run: &Run, path: &str) -> Unchanged {
    let mut found = Unchanged { documents: 0, refused: None };
    walk_inside(run, path, &mut |seen| {
        run.mark(&seen);
        found.documents = found.documents.saturating_add(u64::from(seen.entry.state.content().is_some()));
        if let State::Failed { reason, .. } = seen.entry.state {
            found.refused.get_or_insert(reason);
        }
        true
    });
    found
}

pub(crate) fn vanished(run: &Run, path: &str) -> Vec<Entry> {
    let mut gone = Vec::new();
    walk_inside(run, path, &mut |seen| {
        if run.mark(&seen) {
            gone.push(Entry { path: seen.entry.path, state: State::Gone });
        }
        true
    });
    gone
}

pub(crate) struct Settled {
    pub(crate) file: Entry,
    pub(crate) refused: Option<Entry>,
}

pub(crate) fn settled(run: &Run, file: Entry, trial: Option<Trial>) -> Settled {
    let Some(lacking) = run.gaps.take(&file.path) else { return Settled { file, refused: None } };
    let path = inside_file(&file.path);
    if let Some(known) = located(run, &path) {
        run.mark(&known);
    }
    let Stamp { size, changed } = RECORD;
    Settled {
        file: if lacking.passing() { unsettled(file) } else { file },
        refused: Some(Entry { path, state: State::Failed { size, changed, reason: lacking.told(), trial } }),
    }
}

pub(crate) fn unsettled(file: Entry) -> Entry {
    Entry { state: file.state.stamped(Stamp::UNSETTLED), ..file }
}

pub(crate) fn spared(run: &Run, target: &FetchKind, path: &str) -> bool {
    target.kind().is_none_or(|kind| !kind.nests) || !refusal(run, path).is_some_and(|trial| raised(&trial, target))
}

pub(crate) fn cut_off(run: &Run, target: &FetchKind, path: &str) -> bool {
    refusal(run, path).is_some_and(|trial| stands(Some(&trial), target))
}

fn refusal(run: &Run, path: &str) -> Option<Trial> {
    let State::Failed { trial, .. } = located(run, &inside_file(path))?.entry.state else { return None };
    trial
}

pub(crate) fn leave_unheld(run: &Run, path: &str, short: &Shortfall) {
    run.spared.keep_under(&inside_file(path));
    run.reading.iter().for_each(|reading| reading.lack_room(path.to_owned(), short));
}

pub(crate) fn failed(run: &Run, path: String, stamp: Stamp, mishap: Mishap) -> Option<Entry> {
    let Mishap { reason, trial, passing } = mishap;
    if passing {
        run.spared.keep_under(&inside_file(&path));
        let found = standing(run, &path);
        if found || path_held(run, &path).is_some() {
            run.fail(path, format!("{reason}{}", if found { stays(run) } else { "" }));
            return None;
        }
    }
    run.fail(path.clone(), reason.clone());
    let Stamp { size, changed } = stamp;
    Some(Entry { path, state: State::Failed { size, changed, reason, trial } })
}

fn stays(run: &Run) -> &'static str {
    if run.begun_with().manifest().lacking { "" } else { STAYS }
}

pub(crate) fn fail_folder(run: &Run, folder: String, failure: &Failure) {
    run.spared.keep_under(&below(&folder, ""));
    if !folder.is_empty() {
        return fail_unread(run, folder, &failure.to_string());
    }
    let back = if matches!(failure, Failure::Missing(_)) { format!(": {WAY_BACK}") } else { String::new() };
    run.fail(folder, format!("{UNLISTED}: {failure}{back}"));
}

pub(crate) fn spare_documents(run: &Run) {
    let begun_with = run.begun_with();
    let (manifest, parts) = (begun_with.manifest(), begun_with.parts());
    let uncounted = manifest.lacking && !parts.is_empty();
    let known = manifest.documents.saturating_add(manifest.listed.documents);
    if !anything_met(run) && (known > 0 || uncounted) {
        run.spared.keep_under("");
        run.fail(String::new(), format!("{BARED}: {WAY_BACK}"));
    }
}

pub(crate) fn fail_unread(run: &Run, path: String, reason: &str) {
    run.spared.keep_under(&inside_file(&path));
    let stays = if standing(run, &path) { stays(run) } else { "" };
    run.fail(path, format!("{reason}{stays}"));
}

fn standing(run: &Run, path: &str) -> bool {
    let mut found = located(run, path).is_some_and(|known| known.entry.state.content().is_some());
    let folder = format!("{path}/");
    walk_inside(run, path, &mut |seen| {
        found = found || seen.entry.state.content().is_some();
        !found
    });
    walk_under(run, &folder, &mut |seen| {
        found = found || file_of(&seen.entry).len() > folder.len() && seen.entry.state.content().is_some();
        !found
    });
    found
}

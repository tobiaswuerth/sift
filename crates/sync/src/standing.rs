use sift_store::catalog::{Entry, Stamp, State};

use crate::run::{RECORD, Run, checked, located, of_record, stored};

const UNSETTLED: Stamp = Stamp { size: u64::MAX, changed: 0 };
const STAYS: &str = "; what an earlier sync read of it is still found";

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

fn inside(path: &str) -> String {
    format!("{path}#")
}

fn within(run: &Run, path: &str) -> Unchanged {
    let prefix = inside(path);
    let mut found = Unchanged { documents: 0, refused: None };
    let scan = run.before.catalog().scan(run.collection.working(), &prefix, &mut |entry| {
        let under = entry.path.starts_with(&prefix);
        if under && of_record(&entry) {
            found.documents = found.documents.saturating_add(u64::from(entry.state.content().is_some()));
            if let State::Failed { reason, .. } = entry.state {
                found.refused = Some(reason);
            }
        }
        under
    });
    checked(run, scan.map(|()| found), Unchanged { documents: 0, refused: None })
}

pub(crate) struct Settled {
    pub(crate) file: Entry,
    pub(crate) refused: Option<Entry>,
}

pub(crate) fn settled(run: &Run, file: Entry) -> Settled {
    let Some(lacking) = run.gaps.take(&file.path) else { return Settled { file, refused: None } };
    let path = inside(&file.path);
    if let Some(known) = located(run, &path) {
        run.mark(&known);
    }
    let file = if lacking.contested() { unsettled(file) } else { file };
    let Stamp { size, changed } = RECORD;
    Settled {
        file,
        refused: Some(Entry { path, state: State::Failed { size, changed, reason: lacking.told(), trial: None } }),
    }
}

fn unsettled(file: Entry) -> Entry {
    let Stamp { size, changed } = UNSETTLED;
    let content = file.state.content().copied();
    Entry { state: State::Held { size, changed, content }, ..file }
}

pub(crate) fn fail_unread(run: &Run, path: String, reason: &str) {
    let stays = if standing(run, &path) { STAYS } else { "" };
    run.fail(path, format!("{reason}{stays}"));
}

fn standing(run: &Run, path: &str) -> bool {
    let own = located(run, path).is_some_and(|known| known.entry.state.content().is_some());
    own || held_under(run, &inside(path), of_record) || held_under(run, &format!("{path}/"), |_| true)
}

fn held_under(run: &Run, prefix: &str, meant: fn(&Entry) -> bool) -> bool {
    let mut found = false;
    let scan = run.before.catalog().scan(run.collection.working(), prefix, &mut |entry| {
        let under = entry.path.starts_with(prefix);
        found = under && meant(&entry) && entry.state.content().is_some();
        under && !found
    });
    stored(run, scan.map(|()| found))
}

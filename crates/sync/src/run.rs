use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use sift_convert::ConverterKind;
use sift_core::hash::ContentHash;
use sift_core::held::locked;
use sift_core::num::at;
use sift_encode::Encoder;
use sift_index::collection::Collection;
use sift_index::lex::RULES;
use sift_index::snapshot::{Part, Snapshot};
use sift_store::catalog::{Entry, Position, State};
use sift_store::failure::Failure;
use sift_store::manifest::Segment;

use crate::marks::Marks;
use crate::meaning::Pass;
use crate::merge::Fold;
use crate::plan::{Plan, WORD_COUNT};
use crate::report::{Dropped, MOST_NAMED, Shortfall, Skipped};
use crate::source::Source;
use crate::work::Ready;

pub(crate) struct Sealed {
    pub(crate) segment: Segment,
    pub(crate) contents: Vec<ContentHash>,
}

#[derive(Default)]
pub(crate) struct Done {
    pub(crate) sealed: Vec<Sealed>,
    pub(crate) entries: Vec<Entry>,
    pub(crate) finals: Vec<Entry>,
}

#[derive(Default)]
pub(crate) struct Pending {
    pub(crate) ready: Vec<Ready>,
    pub(crate) rows: usize,
    pub(crate) bytes: u64,
}

#[derive(Default)]
pub(crate) struct Tallies {
    pub(crate) unchanged: AtomicU64,
    pub(crate) skipped: AtomicU64,
    pub(crate) passages: AtomicU64,
}

pub(crate) enum Sighting {
    Again,
    Missing,
    Found(Entry),
}

#[derive(Clone, Copy)]
pub(crate) enum Sort {
    File,
    Record,
}

#[derive(Clone, Default)]
pub(crate) struct Failed {
    pub(crate) kept: BTreeSet<Skipped>,
    pub(crate) count: u64,
}

#[derive(Default)]
struct DroppedFields {
    count: u64,
    firsts: BTreeMap<String, FirstDropped>,
}

#[derive(Clone)]
struct FirstDropped {
    line: u64,
    field: String,
}

pub(crate) struct Ended {
    pub(crate) failed: Failed,
    pub(crate) skipped: Vec<Skipped>,
    pub(crate) fault: Option<Failure>,
    pub(crate) dropped: u64,
    pub(crate) dropped_fields: Vec<Dropped>,
}

#[derive(Default)]
pub(crate) struct Claims {
    held: Mutex<HashSet<ContentHash>>,
}

impl Claims {
    fn take(&self, content: &ContentHash, stored: impl FnOnce() -> Result<bool, Failure>) -> Result<bool, Failure> {
        let mut held = locked(&self.held);
        Ok(!held.contains(content) && !stored()? && held.insert(*content))
    }
}

pub(crate) struct Run {
    pub(crate) source: Arc<dyn Source>,
    pub(crate) collection: Arc<Collection>,
    pub(crate) before: Arc<Snapshot>,
    pub(crate) rederiving: bool,
    pub(crate) losses: u64,
    pub(crate) plan: Plan,
    pub(crate) encoding: Option<Arc<Pass>>,
    pub(crate) meaning_refusal: Option<String>,
    pub(crate) worded: AtomicUsize,
    pub(crate) pending: Mutex<Pending>,
    pub(crate) done: Mutex<Done>,
    pub(crate) counts: Tallies,
    pub(crate) folding: Mutex<Vec<Fold>>,
    pub(crate) fixed: Mutex<HashSet<u64>>,
    pub(crate) folders: Mutex<HashSet<u128>>,
    pub(crate) records: Mutex<HashMap<u128, String>>,
    addresses: Mutex<HashSet<u128>>,
    marks: Mutex<Marks>,
    kept: Mutex<HashSet<String>>,
    pub(crate) claims: Claims,
    failed: Mutex<Failed>,
    skipped: Mutex<BTreeSet<Skipped>>,
    dropped_fields: Mutex<DroppedFields>,
    fault: Mutex<Option<Failure>>,
    pub(crate) waited: Mutex<Option<Shortfall>>,
}

struct Fitted {
    pass: Option<Arc<Pass>>,
    refusal: Option<String>,
}

fn prepared(collection: &Arc<Collection>, before: &Arc<Snapshot>, encoder: Option<&Arc<dyn Encoder>>) -> Fitted {
    let Some(encoder) = encoder else {
        return Fitted { pass: None, refusal: None };
    };
    match Pass::admit(collection, encoder, before, WORD_COUNT) {
        Ok(pass) => Fitted { pass: Some(Arc::new(pass)), refusal: None },
        Err(failure) => Fitted { pass: None, refusal: Some(failure.to_string()) },
    }
}

impl Run {
    pub(crate) fn new(source: Arc<dyn Source>, collection: Arc<Collection>, plan: Plan) -> Self {
        let turn = collection.turn();
        let (before, losses) = (turn.snapshot(), turn.losses());
        drop(turn);
        let rederiving = before.manifest().lacking || before.parts().iter().any(|part| part.rules != RULES);
        let rows: Vec<u64> = before.catalog().layers().iter().map(|layer| layer.rows()).collect();
        let Fitted { pass, refusal } = prepared(&collection, &before, plan.encoder.as_ref());
        Self {
            source,
            collection,
            before,
            rederiving,
            losses,
            plan,
            encoding: pass,
            meaning_refusal: refusal,
            worded: AtomicUsize::new(0),
            pending: Mutex::default(),
            done: Mutex::default(),
            counts: Tallies::default(),
            folding: Mutex::default(),
            fixed: Mutex::default(),
            folders: Mutex::default(),
            records: Mutex::default(),
            addresses: Mutex::default(),
            marks: Mutex::new(Marks::new(&rows)),
            kept: Mutex::default(),
            claims: Claims::default(),
            failed: Mutex::default(),
            skipped: Mutex::default(),
            dropped_fields: Mutex::default(),
            fault: Mutex::default(),
            waited: Mutex::default(),
        }
    }

    pub(crate) fn see(&self, path: &str, role: Sort) -> Sighting {
        observe(self, path, role)
    }

    pub(crate) fn keep_under(&self, prefix: &str) {
        locked(&self.kept).insert(prefix.to_owned());
    }

    pub(crate) fn unseen(&self) -> Result<Vec<Entry>, Failure> {
        let (marks, kept) = (locked(&self.marks), locked(&self.kept));
        let mut gone = Vec::new();
        self.before.catalog().walk(self.collection.patient(), "", &mut |placed| {
            let path = placed.entry.path.as_str();
            if !kept_whole(&kept, path) && !marks.contains(placed.layer, placed.row) {
                gone.push(Entry { path: placed.entry.path, state: State::Gone });
            }
            true
        })?;
        Ok(gone)
    }

    pub(crate) fn claim(&self, content: &ContentHash, kind: Option<&ConverterKind>) -> bool {
        let claimed = self.claims.take(content, || {
            let (snapshot, io) = (self.collection.snapshot(), self.collection.patient());
            let places = snapshot.places(io, content)?.into_iter().rev();
            let held = places.filter_map(|seat| Some((snapshot.parts().get(at(seat.part))?, seat.content)));
            let Some((part, number)) = held.into_iter().find(|(part, _)| current(part, kind)) else {
                return Ok(false);
            };
            if part.opened.rows.rows_of(io, number)?.any(|row| part.dead.contains(row)) {
                locked(&self.fixed).insert(part.opened.id);
            }
            Ok(true)
        });
        stored(self, claimed)
    }

    pub(crate) fn note(&self, entry: Entry) {
        locked(&self.done).entries.push(entry);
    }

    pub(crate) fn fail(&self, path: String, reason: String) {
        let mut failed = locked(&self.failed);
        failed.count = failed.count.saturating_add(1);
        remember(&mut failed.kept, Skipped { path, reason });
    }

    pub(crate) fn stop(&self, failure: Failure) {
        locked(&self.fault).get_or_insert(failure);
    }

    pub(crate) fn stopped(&self) -> bool {
        locked(&self.fault).is_some()
    }

    pub(crate) fn ended(&self) -> Ended {
        let count = locked(&self.dropped_fields).count;
        let firsts = locked(&self.dropped_fields).firsts.clone();
        let skipped = std::mem::take(&mut *locked(&self.skipped)).into_iter().collect();
        Ended {
            failed: std::mem::take(&mut *locked(&self.failed)),
            skipped,
            fault: locked(&self.fault).take(),
            dropped: count,
            dropped_fields: listed(&firsts),
        }
    }
}

pub(crate) fn viewed(run: &Run) -> Ended {
    let count = locked(&run.dropped_fields).count;
    let firsts = locked(&run.dropped_fields).firsts.clone();
    let skipped = locked(&run.skipped).iter().cloned().collect();
    Ended {
        failed: locked(&run.failed).clone(),
        skipped,
        fault: locked(&run.fault).clone(),
        dropped: count,
        dropped_fields: listed(&firsts),
    }
}

fn listed(firsts: &BTreeMap<String, FirstDropped>) -> Vec<Dropped> {
    firsts.iter().map(|(path, held)| Dropped { path: path.clone(), field: held.field.clone() }).collect()
}

pub(crate) fn ask_work(run: &Run) {
    run.worded.fetch_add(1, Ordering::SeqCst);
}

pub(crate) fn done_work(run: &Run) {
    run.worded.fetch_sub(1, Ordering::SeqCst);
}

pub(crate) fn quiet(run: &Run) -> bool {
    run.worded.load(Ordering::SeqCst) == 0
}

fn remember(kept: &mut BTreeSet<Skipped>, skipped: Skipped) {
    kept.insert(skipped);
    if kept.len() > MOST_NAMED {
        kept.pop_last();
    }
}

pub(crate) fn skip(run: &Run, path: String, reason: String) {
    run.counts.skipped.fetch_add(1, Ordering::Relaxed);
    remember(&mut locked(&run.skipped), Skipped { path, reason });
}

pub(crate) fn note_fields(run: &Run, path: &str, line: u64, count: u64, field: Option<&str>) {
    let mut dropped = locked(&run.dropped_fields);
    dropped.count = dropped.count.saturating_add(count);
    let Some(field) = field else { return };
    let earlier = dropped.firsts.get(path).is_some_and(|held| held.line <= line);
    if !earlier {
        dropped.firsts.insert(path.to_owned(), FirstDropped { line, field: field.to_owned() });
    }
}

fn current(part: &Part, wanted: Option<&ConverterKind>) -> bool {
    let converted = wanted.is_none_or(|wanted| {
        part.converts.iter().any(|conversion| conversion.name == wanted.name && conversion.version == wanted.version)
    });
    part.rules == RULES && converted
}

pub(crate) fn holds(run: &Run, content: &ContentHash, kind: Option<&ConverterKind>) -> bool {
    let held = (|| {
        let (snapshot, io) = (run.collection.snapshot(), run.collection.patient());
        let places = snapshot.places(io, content)?.into_iter().rev();
        let parts = places.filter_map(|seat| snapshot.parts().get(at(seat.part)));
        Ok(parts.into_iter().any(|part| current(part, kind)))
    })();
    stored(run, held)
}

fn stored(run: &Run, held: Result<bool, Failure>) -> bool {
    held.unwrap_or_else(|failure| {
        run.stop(failure);
        false
    })
}

pub(crate) fn unchanged_documents(run: &Run, path: &str, sort: Sort, entry: &Entry) -> u64 {
    match &entry.state {
        State::Held { content: Some(_), .. } => 1,
        State::Held { content: None, .. } if matches!(sort, Sort::Record) => records_under(run, path),
        State::Held { content: None, .. } | State::Failed { .. } | State::Gone => 0,
    }
}

fn records_under(run: &Run, path: &str) -> u64 {
    let prefix = format!("{path}#");
    let mut count = 0_u64;
    let scan = run.before.catalog().scan(run.collection.patient(), &prefix, &mut |entry| {
        let under = entry.path.starts_with(&prefix);
        count = count.saturating_add(u64::from(under));
        under
    });
    if stored(run, scan.map(|()| true)) { count } else { 0 }
}

fn observe(run: &Run, path: &str, role: Sort) -> Sighting {
    let hash = ContentHash::of(path.as_bytes()).short();
    if path.contains('#') && taken(run, hash) {
        return Sighting::Again;
    }
    match run.before.catalog().locate(run.collection.patient(), path) {
        Ok(Some(placed)) => found(run, placed),
        Ok(None) => {
            if matches!(role, Sort::File) && path.contains('#') {
                locked(&run.addresses).insert(hash);
            }
            Sighting::Missing
        }
        Err(failure) => {
            run.stop(failure);
            Sighting::Missing
        }
    }
}

fn taken(run: &Run, hash: u128) -> bool {
    locked(&run.records).contains_key(&hash) || locked(&run.addresses).contains(&hash)
}

fn found(run: &Run, placed: Position) -> Sighting {
    if !locked(&run.marks).insert(placed.layer, placed.row) {
        return Sighting::Again;
    }
    Sighting::Found(placed.entry)
}

fn kept_whole(kept: &HashSet<String>, path: &str) -> bool {
    let bounds = path.char_indices().filter(|(_, letter)| *letter == '/' || *letter == '#');
    let prefixes = bounds.filter_map(|(place, _)| path.get(..=place));
    std::iter::once("").chain(prefixes).any(|prefix| kept.contains(prefix))
}

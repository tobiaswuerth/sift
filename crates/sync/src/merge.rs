use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use sift_core::held::locked;
use sift_core::rows::RowSet;
use sift_index::clustered::clusterable;
use sift_index::collection::Collection;
use sift_index::merge::{Merged, Target, carried_after, join, merged, wanted};
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::vectors::{Extent, Vectors};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, Buried, Conversion, Segment, dead_name, lex_name, text_name, vector_name};

pub use crate::fold::Fold;
use crate::fold::room;
use crate::resting::Resting;

pub(crate) const MERGE_FAN: usize = 8;
pub(crate) const PRESSURE_FAN: usize = 2;
const FINAL: u32 = 1 << 24;
const DEAD_SHARE: u32 = 5;
pub(crate) const TIER_BITS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub rows: u32,
    pub fan: usize,
    pub dead_share: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self { rows: FINAL, fan: MERGE_FAN, dead_share: DEAD_SHARE }
    }
}

pub fn merges(collection: &Arc<Collection>) -> Result<u64, Failure> {
    let mut published = 0_u64;
    let mut left: HashSet<u64> = HashSet::new();
    while let Some(fold) = due(&collection.snapshot(), &|id| left.contains(&id), Limits::default()) {
        if folded(collection, &fold, &|_| false)? {
            published = published.saturating_add(1);
        } else {
            left.extend(fold.segments());
        }
    }
    Ok(published)
}

pub fn joins(collection: &Arc<Collection>) -> Result<(), Failure> {
    let mut left: HashSet<u64> = HashSet::new();
    while let Some(fold) = due_join(&collection.snapshot(), &|id| left.contains(&id)) {
        if !folded(collection, &fold, &|_| false)? {
            left.extend(fold.segments());
        }
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
struct Class {
    tier: u32,
    encoded: bool,
    rules: u64,
    converts: Vec<Conversion>,
}

struct Open {
    id: u64,
    rows: u32,
    class: Class,
}

#[must_use]
pub fn due(snapshot: &Snapshot, busy: &dyn Fn(u64) -> bool, limits: Limits) -> Option<Fold> {
    due_merge(snapshot, busy, limits).or_else(|| due_join(snapshot, busy))
}

pub(crate) fn due_merge(snapshot: &Snapshot, busy: &dyn Fn(u64) -> bool, limits: Limits) -> Option<Fold> {
    let free: Vec<&Part> = snapshot.parts().iter().filter(|part| !busy(part.opened.id)).collect();
    let live = |part: &Part| part.opened.rows.count().saturating_sub(part.dead.count());
    let wasteful = free
        .iter()
        .find(|part| kind(part).is_some() && part.dead.count().saturating_mul(limits.dead_share) > part.dead.rows());
    if let Some(part) = wasteful {
        return Some(Fold::Merge(vec![part.opened.id]));
    }
    let class = |part: &Part| {
        Some(Class { tier: tier(live(part)), encoded: kind(part)?, rules: part.rules, converts: part.converts.clone() })
    };
    let open: Vec<Open> = free
        .iter()
        .filter(|part| live(part) < limits.rows)
        .filter_map(|part| Some(Open { id: part.opened.id, rows: live(part), class: class(part)? }))
        .collect();
    let weight = |group: &Vec<&Open>| group.iter().fold(0_u64, |rows, part| rows.saturating_add(u64::from(part.rows)));
    let mut classes = classed(&open);
    classes.retain_mut(|alike| {
        alike.sort_by_key(|part| part.rows);
        alike.truncate(limits.fan);
        alike.len() >= limits.fan
    });
    let cheapest = classes.into_iter().min_by_key(weight)?;
    let along = open.iter().filter(|part| rides_along(part, &cheapest)).take(limits.fan);
    Some(Fold::Merge(cheapest.iter().copied().chain(along).map(|part| part.id).collect()))
}

fn classed(open: &[Open]) -> Vec<Vec<&Open>> {
    let mut classes: Vec<Vec<&Open>> = Vec::new();
    for part in open {
        match classes.iter_mut().find(|alike| alike.first().is_some_and(|first| first.class == part.class)) {
            Some(alike) => alike.push(part),
            None => classes.push(vec![part]),
        }
    }
    classes
}

fn rides_along(part: &Open, group: &[&Open]) -> bool {
    let joins = |other: &&Open| {
        other.id != part.id && other.class.rules == part.class.rules && other.class.converts == part.class.converts
    };
    part.rows == 0 && group.iter().all(joins)
}

#[must_use]
pub fn due_join(snapshot: &Snapshot, busy: &dyn Fn(u64) -> bool) -> Option<Fold> {
    snapshot.parts().iter().filter(|part| !busy(part.opened.id)).find_map(scattered)
}

fn scattered(part: &Part) -> Option<Fold> {
    let mut files: Vec<&Arc<Vectors>> = part.vectors.iter().collect();
    files.sort_by_key(|vectors| vectors.first());
    let join = |chosen: &[&Arc<Vectors>]| {
        Some(Fold::Join { segment: part.opened.id, files: chosen.iter().map(|vectors| vectors.id()).collect() })
    };
    if kind(part) == Some(true) {
        let plain = files.iter().any(|vectors| vectors.clustering().clusters == 0 && clusterable(vectors.rows()));
        return if files.len() > 1 || plain { join(&files) } else { None };
    }
    (0..tier(u32::MAX)).find_map(|most| lifted(&files, most)).and_then(join)
}

fn lifted<'a>(files: &'a [&'a Arc<Vectors>], most: u32) -> Option<&'a [&'a Arc<Vectors>]> {
    let larger = files.iter().rposition(|vectors| tier(vectors.rows()) > most);
    let newest = files.get(larger.map_or(0, |last| last.saturating_add(1))..)?;
    let rows = newest.iter().fold(0_u32, |rows, vectors| rows.saturating_add(vectors.rows()));
    (tier(rows) > most).then_some(newest)
}

const fn tier(rows: u32) -> u32 {
    rows.bit_width() / TIER_BITS
}

fn kind(part: &Part) -> Option<bool> {
    if part.vectors.is_empty() {
        return Some(false);
    }
    (covered(&part.vectors) == part.opened.rows.count()).then_some(true)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fate {
    Published,
    Postponed,
    Refused,
}

pub fn folded(collection: &Arc<Collection>, fold: &Fold, held: &dyn Fn(u64) -> bool) -> Result<bool, Failure> {
    Ok(fate(collection, fold, held, &Mutex::default())? == Fate::Published)
}

pub(crate) fn fate(
    collection: &Arc<Collection>,
    fold: &Fold,
    held: &dyn Fn(u64) -> bool,
    resting: &Mutex<Resting>,
) -> Result<Fate, Failure> {
    let writing = collection.files().writing();
    let snapshot = collection.snapshot();
    if room(collection, &snapshot, std::slice::from_ref(fold), 0)?.is_some() {
        return Ok(Fate::Postponed);
    }
    let found = |id: &u64| snapshot.parts().iter().find(|part| part.opened.id == *id);
    let (names, fate) = match fold {
        Fold::Merge(ids) => {
            let parts: Vec<&Part> = snapshot.parts().iter().filter(|part| ids.contains(&part.opened.id)).collect();
            if parts.len() != ids.len() {
                return Ok(Fate::Refused);
            }
            let target = Target { segment: collection.fresh(), vectors: collection.fresh() };
            let rested = locked(resting).bare().clone();
            let merged = merged(collection, &parts, target, &rested)?;
            let replacing = Replacing { parts: &parts, merged: &merged };
            (replacing.names(), replacing.published(collection, held, resting)?)
        }
        Fold::Join { segment, files } => {
            let Some(Fusion { name, joined }) =
                found(segment).map(|part| gathered(collection, part, files)).transpose()?.flatten()
            else {
                return Ok(Fate::Refused);
            };
            (vec![name], attached(collection, *segment, files, joined)?)
        }
    };
    if fate == Fate::Published {
        collection.files().sweep()?;
    } else {
        collection.files().discard(&names)?;
    }
    drop(writing);
    Ok(fate)
}

struct Replacing<'a> {
    parts: &'a [&'a Part],
    merged: &'a Merged,
}

impl Replacing<'_> {
    fn names(&self) -> Vec<String> {
        let segment = &self.merged.segment;
        let encoded = segment.parts.iter().map(|part| vector_name(segment.id, part.id));
        [text_name(segment.id), lex_name(segment.id)].into_iter().chain(encoded).collect()
    }

    fn published(
        &self,
        collection: &Collection,
        held: &dyn Fn(u64) -> bool,
        resting: &Mutex<Resting>,
    ) -> Result<Fate, Failure> {
        let turn = collection.turn();
        let now = turn.snapshot();
        let mut resting = locked(resting);
        if self.parts.iter().any(|part| resting.on_dead(part)) || self.missed(collection, &resting)? {
            return Ok(Fate::Postponed);
        }
        let Some(died) = self.died(&now, held) else { return Ok(Fate::Refused) };
        let ids: Vec<u64> = self.parts.iter().map(|part| part.opened.id).collect();
        let mut manifest = now.manifest().clone();
        let Some(last) = manifest.segments.iter().rposition(|segment| ids.contains(&segment.id)) else {
            return Ok(Fate::Refused);
        };
        let after = manifest.segments.split_off(last);
        manifest.segments.retain(|segment| !ids.contains(&segment.id));
        let kept_any = self.merged.contents > 0;
        if kept_any {
            manifest.segments.push(self.segment(collection, &died)?);
        }
        manifest.segments.extend(after.into_iter().skip(1));
        turn.publish(manifest)?;
        let Segment { id, rows, .. } = self.merged.segment;
        for (part, kept) in self.parts.iter().zip(&self.merged.kept) {
            resting.follow(part.opened.id, &|row| kept.row(row), id, rows);
        }
        drop(resting);
        if !kept_any {
            collection.files().discard(&self.names())?;
        }
        Ok(Fate::Published)
    }

    fn missed(&self, collection: &Collection, resting: &Resting) -> Result<bool, Failure> {
        let (now, io) = (collection.snapshot(), collection.working());
        let mut missed = false;
        for (part, kept) in self.parts.iter().zip(&self.merged.kept) {
            for content in kept.bare() {
                missed |= wanted(io, content, &now, resting.bare())?;
            }
            for content in kept.beside() {
                let carried = carried_after(io, content, &now, part, self.parts)?;
                missed |= !carried && wanted(io, content, &now, resting.bare())?;
            }
        }
        Ok(missed)
    }

    fn died(&self, now: &Snapshot, held: &dyn Fn(u64) -> bool) -> Option<RowSet> {
        let mut died = RowSet::empty(self.merged.segment.rows);
        for (part, kept) in self.parts.iter().zip(&self.merged.kept) {
            let current = now.parts().iter().find(|current| current.opened.id == part.opened.id)?;
            let same_files =
                current.vectors.iter().map(|vectors| vectors.id()).eq(part.vectors.iter().map(|vectors| vectors.id()));
            if !same_files || held(part.opened.id) || revived(&part.dead, &current.dead) {
                return None;
            }
            let since = (0..part.dead.rows()).filter(|row| current.dead.contains(*row));
            since.filter_map(|row| kept.row(row)).for_each(|row| died.insert(row));
        }
        Some(died)
    }

    fn segment(&self, collection: &Collection, died: &RowSet) -> Result<Segment, Failure> {
        let mut segment = self.merged.segment.clone();
        if died.count() > 0 {
            let version = collection.fresh();
            let rows = packed(&[Tagged { tag: "rows", bytes: &died.encode() }]);
            let imprint = collection.files().place(&dead_name(segment.id, version), &rows)?;
            segment.dead = Some(Buried { version, imprint });
        }
        Ok(segment)
    }
}

fn revived(before: &Arc<RowSet>, now: &Arc<RowSet>) -> bool {
    !Arc::ptr_eq(before, now) && (0..before.rows()).any(|row| before.contains(row) && !now.contains(row))
}

struct Fusion {
    name: String,
    joined: Attached,
}

fn gathered(collection: &Collection, part: &Part, ids: &[u64]) -> Result<Option<Fusion>, Failure> {
    let mut files: Vec<Arc<Vectors>> =
        part.vectors.iter().filter(|vectors| ids.contains(&vectors.id())).cloned().collect();
    files.sort_by_key(|vectors| vectors.first());
    let side_by_side = files
        .windows(2)
        .all(|pair| matches!(pair, [one, next] if one.first().checked_add(one.rows()) == Some(next.first())));
    let Some((first, width)) = files.first().map(|vectors| (vectors.first(), vectors.width())) else { return Ok(None) };
    if files.len() != ids.len() || !side_by_side || files.iter().any(|vectors| vectors.width() != width) {
        return Ok(None);
    }
    let rows = files.iter().map(|vectors| vectors.rows()).sum();
    let id = collection.fresh();
    let name = vector_name(part.opened.id, id);
    let imprint = join(collection, &part.holding(files), &name, Extent { first, rows, width })?;
    Ok(Some(Fusion { name, joined: Attached { id, first, rows, imprint } }))
}

fn attached(collection: &Collection, segment: u64, files: &[u64], joined: Attached) -> Result<Fate, Failure> {
    let turn = collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    let Some(held) = manifest.segments.iter_mut().find(|held| held.id == segment) else { return Ok(Fate::Refused) };
    let place = held.parts.iter().position(|part| files.contains(&part.id));
    let all = files.iter().all(|id| held.parts.iter().any(|part| part.id == *id));
    let Some(place) = place.filter(|_| all) else { return Ok(Fate::Refused) };
    held.parts.retain(|part| !files.contains(&part.id));
    held.parts.insert(place.min(held.parts.len()), joined);
    turn.publish(manifest)?;
    Ok(Fate::Published)
}

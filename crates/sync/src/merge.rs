use std::collections::HashSet;
use std::sync::Arc;

use sift_core::rows::RowSet;
use sift_index::collection::Collection;
use sift_index::merge::{Merged, Target, join, merged};
use sift_index::scan::covered;
use sift_index::snapshot::{Part, Snapshot};
use sift_index::vectors::{Extent, Vectors};
use sift_store::container::{Tagged, packed};
use sift_store::failure::Failure;
use sift_store::manifest::{Attached, Segment, dead_name, lex_name, text_name, vector_name};

const MERGE_FAN: usize = 8;
const FINAL: u32 = 1 << 24;
const DEAD_SHARE: u32 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fold {
    Merge(Vec<u64>),
    Join { segment: u64, files: Vec<u64> },
}

impl Fold {
    #[must_use]
    pub fn segments(&self) -> &[u64] {
        match self {
            Self::Merge(ids) => ids,
            Self::Join { segment, .. } => std::slice::from_ref(segment),
        }
    }
}

pub fn merges(collection: &Arc<Collection>) -> Result<u64, Failure> {
    let mut published = 0_u64;
    let mut left: HashSet<u64> = HashSet::new();
    while let Some(fold) = due(&collection.snapshot(), &|id| left.contains(&id)) {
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
    loop {
        let snapshot = collection.snapshot();
        let mut free = snapshot.parts().iter().filter(|part| !left.contains(&part.opened.id));
        let Some(fold) = free.find_map(scattered) else { return Ok(()) };
        if !folded(collection, &fold, &|_| false)? {
            left.extend(fold.segments());
        }
    }
}

#[derive(PartialEq, Eq)]
struct Class {
    tier: u32,
    encoded: bool,
    rules: u64,
}

#[must_use]
pub fn due(snapshot: &Snapshot, busy: &dyn Fn(u64) -> bool) -> Option<Fold> {
    let free: Vec<&Part> = snapshot.parts().iter().filter(|part| !busy(part.opened.id)).collect();
    let live = |part: &Part| part.opened.rows.count().saturating_sub(part.dead.count());
    let wasteful = free
        .iter()
        .find(|part| kind(part).is_some() && part.dead.count().saturating_mul(DEAD_SHARE) > part.dead.rows());
    if let Some(part) = wasteful {
        return Some(Fold::Merge(vec![part.opened.id]));
    }
    let class = |part: &Part| Some(Class { tier: live(part).bit_width() / 3, encoded: kind(part)?, rules: part.rules });
    let open: Vec<(u64, Class)> =
        free.iter().filter(|part| live(part) < FINAL).filter_map(|part| Some((part.opened.id, class(part)?))).collect();
    let tier = open.iter().find_map(|(_, wanted)| {
        let alike: Vec<u64> = open.iter().filter(|(_, other)| other == wanted).map(|(id, _)| *id).collect();
        (alike.len() >= MERGE_FAN).then(|| alike.into_iter().take(MERGE_FAN).collect())
    });
    tier.map(Fold::Merge).or_else(|| free.into_iter().find_map(scattered))
}

fn scattered(part: &Part) -> Option<Fold> {
    let mut files: Vec<&Arc<Vectors>> = part.vectors.iter().collect();
    files.sort_by_key(|vectors| vectors.first());
    let join = |chosen: &[&Arc<Vectors>]| {
        Some(Fold::Join { segment: part.opened.id, files: chosen.iter().map(|vectors| vectors.id()).collect() })
    };
    if kind(part) == Some(true) {
        return if files.len() > 1 { join(&files) } else { None };
    }
    let newest = files.get(files.len().checked_sub(MERGE_FAN)?..)?;
    let tier = |vectors: &&Arc<Vectors>| vectors.rows().bit_width() / 3;
    let alike = newest.windows(2).all(|pair| matches!(pair, [one, next] if tier(one) == tier(next)));
    if alike { join(newest) } else { None }
}

fn kind(part: &Part) -> Option<bool> {
    if part.vectors.is_empty() {
        return Some(false);
    }
    (covered(&part.vectors) == part.opened.rows.count()).then_some(true)
}

pub fn folded(collection: &Arc<Collection>, fold: &Fold, held: &dyn Fn(u64) -> bool) -> Result<bool, Failure> {
    let snapshot = collection.snapshot();
    let found = |id: &u64| snapshot.parts().iter().find(|part| part.opened.id == *id);
    let (names, published) = match fold {
        Fold::Merge(ids) => {
            let parts: Vec<&Part> = ids.iter().filter_map(found).collect();
            if parts.len() != ids.len() {
                return Ok(false);
            }
            let target = Target { segment: collection.fresh(), vectors: collection.fresh() };
            let merged = merged(collection, &parts, target)?;
            let replacing = Replacing { parts: &parts, merged: &merged, target };
            (replacing.names(), replacing.published(collection, held)?)
        }
        Fold::Join { segment, files } => {
            let Some(Fusion { name, joined }) =
                found(segment).map(|part| gathered(collection, part, files)).transpose()?.flatten()
            else {
                return Ok(false);
            };
            (vec![name], attached(collection, *segment, files, joined)?)
        }
    };
    if !published {
        collection.files().discard(&names)?;
    }
    Ok(published)
}

struct Replacing<'a> {
    parts: &'a [&'a Part],
    merged: &'a Merged,
    target: Target,
}

impl Replacing<'_> {
    fn names(&self) -> Vec<String> {
        let Target { segment, vectors } = self.target;
        let encoded = self.merged.encoded.then(|| vector_name(segment, vectors));
        [text_name(segment), lex_name(segment)].into_iter().chain(encoded).collect()
    }

    fn published(&self, collection: &Collection, held: &dyn Fn(u64) -> bool) -> Result<bool, Failure> {
        let turn = collection.turn();
        let now = turn.snapshot();
        let Some(died) = self.died(&now, held) else { return Ok(false) };
        let ids: Vec<u64> = self.parts.iter().map(|part| part.opened.id).collect();
        let mut manifest = now.manifest().clone();
        let Some(place) = manifest.segments.iter().position(|segment| ids.contains(&segment.id)) else {
            return Ok(false);
        };
        manifest.segments.retain(|segment| !ids.contains(&segment.id));
        let kept_any = self.merged.rows > 0 || self.merged.contents > 0;
        if kept_any {
            manifest.segments.insert(place.min(manifest.segments.len()), self.segment(collection, &died)?);
        }
        turn.publish(manifest)?;
        if !kept_any {
            collection.files().discard(&self.names())?;
        }
        Ok(true)
    }

    fn died(&self, now: &Snapshot, held: &dyn Fn(u64) -> bool) -> Option<RowSet> {
        let mut died = RowSet::empty(self.merged.rows);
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
        let Target { segment: id, vectors } = self.target;
        let rules = self.parts.first().map_or(0, |part| part.rules);
        let mut segment = Segment { id, rows: self.merged.rows, rules, ..Segment::default() };
        if self.merged.encoded {
            segment.parts.push(Attached { id: vectors, first: 0, rows: self.merged.rows });
        }
        if died.count() > 0 {
            let version = collection.fresh();
            collection
                .files()
                .place(&dead_name(id, version), &packed(&[Tagged { tag: "rows", bytes: &died.encode() }]))?;
            segment.dead = Some(version);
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
    join(collection, &part.holding(files), &name, Extent { first, rows, width })?;
    Ok(Some(Fusion { name, joined: Attached { id, first, rows } }))
}

fn attached(collection: &Collection, segment: u64, files: &[u64], joined: Attached) -> Result<bool, Failure> {
    let turn = collection.turn();
    let mut manifest = turn.snapshot().manifest().clone();
    let Some(held) = manifest.segments.iter_mut().find(|held| held.id == segment) else { return Ok(false) };
    let place = held.parts.iter().position(|part| files.contains(&part.id));
    let all = files.iter().all(|id| held.parts.iter().any(|part| part.id == *id));
    let Some(place) = place.filter(|_| all) else { return Ok(false) };
    held.parts.retain(|part| !files.contains(&part.id));
    held.parts.insert(place.min(held.parts.len()), joined);
    turn.publish(manifest)?;
    Ok(true)
}

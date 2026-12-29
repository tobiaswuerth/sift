use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::wire::Damaged;

use crate::failure::Failure;
use crate::files::Io;
use crate::hold_layer::HoldLayerWriter;
use crate::hold_rows::PathRow;
pub use crate::hold_rows::{DrawnAs, DrawnBy, HeldDocument, HeldPages, HeldPath, ListedPage, NewHold, PagesDrawn};
use crate::hold_stack::{DescribedHold, HoldLayer, HoldStack};
use crate::manifest::{HeldLayer, Layered, Manifest};
use crate::stack::{Sortable, Stacked, due, stacked};
use crate::totals::PageSum;

pub(crate) const UNDESCRIBED: &str = "is held without what was read of it: sync again";

#[derive(Clone, Default)]
pub struct Holds {
    pub(crate) stack: HoldStack,
    pub(crate) standing: Vec<u64>,
    pub(crate) listed: PageSum,
}

impl Holds {
    pub fn open(io: Io<'_>, folder: &Path, manifest: &Manifest, known: &Self) -> Result<Self, Failure> {
        let named: Vec<Layered> = manifest.holds.iter().map(|held| held.layer).collect();
        let layers = stacked(io, folder, &named, &known.stack.layers)?;
        let standing = manifest.holds.iter().map(|held| held.standing).collect();
        Ok(Self { stack: HoldStack { layers }, standing, listed: manifest.listed })
    }

    pub fn get(&self, io: Io<'_>, path: &str) -> Result<Option<HeldPath>, Failure> {
        Ok(self.stack.standing(io, path)?.map(|standing| standing.held))
    }

    fn held(&self, io: Io<'_>, content: &ContentHash) -> Result<Option<DescribedHold<'_>>, Failure> {
        if self.stack.holds(io, content)? { self.stack.described(io, content) } else { Ok(None) }
    }

    pub fn document(&self, io: Io<'_>, content: &ContentHash) -> Result<Option<HeldDocument>, Failure> {
        Ok(self.held(io, content)?.map(|found| found.row.document))
    }

    pub fn pages(&self, io: Io<'_>, content: &ContentHash) -> Result<Option<HeldPages>, Failure> {
        self.held(io, content)?.map(|found| found.pages(io)).transpose()
    }

    pub fn converted<T>(
        &self,
        io: Io<'_>,
        content: &ContentHash,
        unpack: impl FnOnce(&[u8]) -> Result<T, Damaged>,
    ) -> Result<Option<T>, Failure> {
        let Some(found) = self.held(io, content)? else { return Ok(None) };
        unpack(&found.converted(io)?).map(Some).map_err(|Damaged| found.damaged())
    }

    pub fn paths(&self, io: Io<'_>, visit: &mut dyn FnMut(HeldPath) -> Result<bool, Failure>) -> Result<(), Failure> {
        self.stack.walk(io, 0, &mut |row| match row {
            PathRow::Held(held) if self.stack.described(io, &held.content)?.is_some() => visit(held),
            PathRow::Held(_) | PathRow::Released { .. } => Ok(true),
        })
    }

    #[must_use]
    pub fn due(&self) -> Option<usize> {
        let stale = self.stack.layers.iter().zip(&self.standing).position(|(layer, standing)| {
            let holding = layer.holding();
            holding.saturating_sub(*standing).saturating_mul(2) > holding
        });
        stale.into_iter().chain(due(&self.stack.layers)).min()
    }

    pub fn fold(&self, io: Io<'_>, from: usize, writer: &mut HoldLayerWriter<'_>) -> Result<(), Failure> {
        self.stack.walk(io, from, &mut |row| {
            let path = match row {
                PathRow::Held(held) if self.stack.described(io, &held.content)?.is_some() => {
                    return writer.hold_path(held).map(|()| true);
                }
                PathRow::Held(HeldPath { path, .. }) | PathRow::Released { path } => path,
            };
            if from > 0 {
                writer.release(&path)?;
            }
            Ok(true)
        })?;
        self.stack.describe(io, from, &mut |found| {
            if found.converted_place() >= from {
                let (pages, converted) = (found.pages(io)?, found.converted(io)?);
                writer.hold(&NewHold { document: found.row.document, pages, converted })?;
            } else {
                writer.draw(&found.drawn_from(io, from)?)?;
            }
            Ok(true)
        })
    }

    pub fn note(&self, manifest: &mut Manifest) {
        let held = layers_named(self).into_iter().zip(&self.standing);
        manifest.holds = held.map(|(layer, standing)| HeldLayer { layer, standing: *standing }).collect();
        manifest.listed = self.listed;
    }
}

#[must_use]
pub fn layers_named(holds: &Holds) -> Vec<Layered> {
    let named = |layer: &Arc<HoldLayer>| Layered { id: layer.mark().id, imprint: layer.container().imprint() };
    holds.stack.layers.iter().map(named).collect()
}

pub fn pages_held(io: Io<'_>, holds: &Holds, content: &ContentHash) -> Result<Option<u64>, Failure> {
    Ok(holds.held(io, content)?.map(|found| found.row.pages))
}

pub fn lists(io: Io<'_>, holds: &Holds, picture: &ContentHash) -> Result<bool, Failure> {
    holds.stack.lists(io, picture)
}

pub fn holders(io: Io<'_>, holds: &Holds, content: &ContentHash) -> Result<Vec<HeldPath>, Failure> {
    let mut holders = Vec::new();
    holds.stack.any_holder(io, content, &mut |held| {
        holders.push(held.clone());
        false
    })?;
    holders.sort_unstable_by(|one, other| one.path.cmp(&other.path));
    holders.dedup_by(|one, other| one.path == other.path);
    Ok(holders)
}

pub fn holds_inside(
    io: Io<'_>,
    holds: &Holds,
    file: &str,
    wanted: &mut dyn FnMut(&str) -> bool,
) -> Result<bool, Failure> {
    let (prefix, mut found) = (format!("{file}#"), false);
    holds.stack.walk_from(io, &prefix, &mut |row| {
        let inside = row.key().starts_with(&prefix);
        found = inside && matches!(&row, PathRow::Held(held) if wanted(&held.path));
        Ok(inside && !found)
    })?;
    Ok(found)
}

pub struct DocumentTaken {
    pub document: HeldDocument,
    pub pages: HeldPages,
}

pub fn taken_from(io: Io<'_>, holds: &Holds, content: &ContentHash) -> Result<DocumentTaken, Failure> {
    let undescribed = || Failure::Refused { path: content.to_string().into(), reason: UNDESCRIBED.to_owned() };
    let found = holds.held(io, content)?.ok_or_else(undescribed)?;
    Ok(DocumentTaken { pages: found.pages(io)?, document: found.row.document })
}

pub fn recounted(io: Io<'_>, holds: Holds) -> Result<Holds, Failure> {
    let stack = holds.stack;
    let mut counts: BTreeMap<usize, u64> = BTreeMap::new();
    let mut listed = PageSum::default();
    stack.walk(io, 0, &mut |row| {
        if let PathRow::Held(HeldPath { path, .. }) = row
            && let Some(found) = stack.standing(io, &path)?
        {
            listed.documents = listed.documents.saturating_add(1);
            counts.entry(found.place).and_modify(|count| *count = count.saturating_add(1)).or_insert(1);
        }
        Ok(true)
    })?;
    stack.describe(io, 0, &mut |found| {
        listed.pages = listed.pages.saturating_add(found.row.pages);
        counts.entry(found.converted_place()).and_modify(|count| *count = count.saturating_add(1)).or_insert(1);
        Ok(true)
    })?;
    let standing = (0..stack.layers.len()).map(|place| counts.get(&place).copied().unwrap_or(0)).collect();
    Ok(Holds { stack, standing, listed })
}

pub fn folded_over(holds: &mut Vec<HeldLayer>, from: usize, by: Option<HeldLayer>) -> Vec<u64> {
    let folded = holds.drain(from..).map(|held| held.layer.id).collect();
    holds.extend(by);
    folded
}

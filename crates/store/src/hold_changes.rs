use std::collections::{BTreeMap, BTreeSet, HashSet};

use sift_core::hash::ContentHash;
use sift_core::num::wide;

use crate::catalog::{Catalog, Entry};
use crate::failure::Failure;
use crate::files::Io;
use crate::hold_layer::HoldLayerWriter;
use crate::hold_rows::{HeldPath, PagesDrawn};
use crate::holds::{Holds, UNDESCRIBED, holders};
use crate::manifest::{HeldLayer, Layered, Manifest};
use crate::totals::PageSum;

#[derive(Default)]
pub struct HoldChanges {
    paths: BTreeMap<String, Option<HeldPath>>,
    drawn: BTreeMap<ContentHash, PagesDrawn>,
    written: Vec<WrittenHolds>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenHolds {
    pub layer: Layered,
    pub pages: BTreeMap<ContentHash, u64>,
}

#[derive(Clone, Copy)]
pub struct RowsEntering<'a> {
    pub rows: &'a [Entry],
    pub contents: &'a HashSet<ContentHash>,
}

pub struct HoldsBefore<'a> {
    pub io: Io<'a>,
    pub catalog: &'a Catalog,
    pub holds: &'a Holds,
}

pub struct HoldStep<'a> {
    paths: BTreeMap<String, Option<&'a HeldPath>>,
    drawn: Vec<&'a PagesDrawn>,
    written: Vec<HeldLayer>,
    standing: Vec<u64>,
    listed: PageSum,
}

impl HoldChanges {
    pub fn hold_path(&mut self, held: HeldPath) {
        self.paths.insert(held.path.clone(), Some(held));
    }

    pub fn release(&mut self, path: String) {
        self.paths.insert(path, None);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.drawn.is_empty() && self.written.is_empty()
    }

    pub fn draw(&mut self, drawn: PagesDrawn) {
        if let Some(earlier) = self.drawn.get_mut(&drawn.document.content) {
            earlier.extend(drawn);
        } else {
            self.drawn.insert(drawn.document.content, drawn);
        }
    }

    pub fn adopt(&mut self, written: WrittenHolds) {
        self.written.push(written);
    }

    #[must_use]
    pub const fn paths(&self) -> &BTreeMap<String, Option<HeldPath>> {
        &self.paths
    }

    pub fn beside<'a>(&'a self, before: &HoldsBefore<'_>, entering: RowsEntering<'a>) -> Result<HoldStep<'a>, Failure> {
        let HoldsBefore { io, holds, .. } = *before;
        let (mut paths, mut standing) = (self.turns(before, entering)?, holds.standing.clone());
        let written = self.written.iter().flat_map(|written| written.pages.keys());
        let mut contents: BTreeSet<ContentHash> = self.drawn.keys().chain(written).copied().collect();
        let mut documents = holds.listed.documents;
        let mut idle = Vec::new();
        for (path, turn) in &paths {
            let known = holds.stack.standing(io, path)?;
            if let Some(count) = known.as_ref().and_then(|known| standing.get_mut(known.place)) {
                *count = count.saturating_sub(1);
                documents = documents.saturating_sub(1);
            }
            documents = documents.saturating_add(u64::from(turn.is_some()));
            contents.extend(known.iter().map(|known| known.held.content).chain(turn.map(|held| held.content)));
            idle.extend((known.is_none() && turn.is_none()).then(|| path.clone()));
        }
        for path in idle {
            paths.remove(&path);
        }
        let listed = PageSum { documents, ..holds.listed };
        let named = self.written.iter().map(|new| HeldLayer { layer: new.layer, standing: 0 }).collect();
        let mut step = HoldStep { paths, drawn: Vec::new(), written: named, standing, listed };
        let coming: BTreeMap<ContentHash, &str> =
            step.paths.values().flatten().map(|held| (held.content, held.path.as_str())).collect();
        for content in contents {
            self.count(before, &content, coming.get(&content).copied(), &mut step)?;
        }
        step.written.retain(|held| held.standing > 0);
        Ok(step)
    }

    fn turns<'a>(
        &'a self,
        before: &HoldsBefore<'_>,
        entering: RowsEntering<'a>,
    ) -> Result<BTreeMap<String, Option<&'a HeldPath>>, Failure> {
        let mut turns: BTreeMap<_, _> = self.paths.iter().map(|(path, held)| (path.clone(), held.as_ref())).collect();
        for Entry { path, state } in entering.rows {
            let known = before.catalog.get(before.io, path)?;
            let enters = state.content().is_some_and(|content| entering.contents.contains(content));
            if !enters && state.repeats(known.as_ref().map(|known| &known.state)) {
                continue;
            }
            let newer = |held: &&HeldPath| state.content().is_some_and(|entered| *entered != held.content);
            let stays = self.paths.get(path).and_then(Option::as_ref).filter(newer);
            turns.insert(path.clone(), stays);
        }
        let holds = before.holds;
        for content in entering.contents.iter().filter(|_| holds.listed.documents > 0) {
            for path in settled_paths(before, content)? {
                turns.entry(path).or_insert(None);
            }
        }
        Ok(turns)
    }

    fn count<'a>(
        &'a self,
        before: &HoldsBefore<'_>,
        content: &ContentHash,
        coming: Option<&str>,
        step: &mut HoldStep<'a>,
    ) -> Result<(), Failure> {
        let HoldsBefore { io, holds, .. } = *before;
        let known = if holds.stack.holds(io, content)? { holds.stack.described(io, content)? } else { None };
        let (was, place) = (known.as_ref().map(|known| known.row.pages), known.map(|known| known.converted_place()));
        let written = self.written.iter().position(|written| written.pages.contains_key(content));
        let stays = holds.stack.any_holder(io, content, &mut |held| !step.paths.contains_key(held.path.as_str()))?;
        step.listed.pages = step.listed.pages.saturating_sub(was.unwrap_or(0));
        let held = coming.is_some() || stays;
        if let Some(count) = place.filter(|_| !held || written.is_some()).and_then(|place| step.standing.get_mut(place))
        {
            *count = count.saturating_sub(1);
        }
        if !held {
            return Ok(());
        }
        let coming_pages = || self.written.get(written?)?.pages.get(content).copied();
        let now = coming_pages().or(was);
        let path = || coming.unwrap_or_default().into();
        let now = now.ok_or_else(|| Failure::Refused { path: path(), reason: UNDESCRIBED.to_owned() })?;
        step.listed.pages = step.listed.pages.saturating_add(now);
        step.drawn.extend(self.drawn.get(content).filter(|_| written.is_none()));
        if let Some(layer) = written.and_then(|own| step.written.get_mut(own)) {
            layer.standing = layer.standing.saturating_add(1);
        }
        Ok(())
    }
}

fn settled_paths(before: &HoldsBefore<'_>, content: &ContentHash) -> Result<Vec<String>, Failure> {
    let HoldsBefore { io, catalog, holds } = *before;
    let mut settled = Vec::new();
    for held in holders(io, holds, content)? {
        let entry = catalog.get(io, &held.path)?.filter(|entry| entry.state.content() == Some(content));
        settled.extend(entry.map(|entry| entry.path));
    }
    Ok(settled)
}

impl HoldStep<'_> {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.paths.is_empty() && self.drawn.is_empty() && self.written.is_empty()
    }

    pub fn write(&self, writer: &mut HoldLayerWriter<'_>) -> Result<(), Failure> {
        if self.listed.documents == 0 {
            return Ok(());
        }
        for (path, turn) in &self.paths {
            match turn {
                Some(held) => writer.hold_path((*held).clone())?,
                None => writer.release(path)?,
            }
        }
        self.drawn.iter().try_for_each(|drawn| writer.draw(drawn))
    }

    pub fn record(&self, layer: Option<Layered>, manifest: &mut Manifest) {
        for (held, standing) in manifest.holds.iter_mut().zip(&self.standing) {
            held.standing = *standing;
        }
        manifest.holds.extend(&self.written);
        let standing = wide(self.paths.values().flatten().count());
        manifest.holds.extend(layer.map(|layer| HeldLayer { layer, standing }));
        manifest.listed = self.listed;
        if self.listed.documents == 0 {
            manifest.holds.clear();
        }
    }
}

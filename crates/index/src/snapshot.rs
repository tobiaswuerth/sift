use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_core::text::headed;
use sift_core::wire::Damaged;
use sift_store::catalog::Catalog;
use sift_store::container::{Container, Imprint};
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::holds::Holds;
use sift_store::manifest::{
    Buried, Conversion, Manifest, Segment, catalog_name, dead_name, held_name, holds_vectors, holds_vectors_of,
    lex_name, pages_name, text_name, vector_name,
};
use sift_store::pages::Pages;
use sift_store::publish::Resumed;
use sift_store::totals::PageTotals;

use crate::rows::{Rows, Span};
use crate::salvage::{Losses, holding, looked, lost};
use crate::scan::covered;
use crate::texts::{Texts, passages};
use crate::vectors::Vectors;
use crate::words::Words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    pub part: u32,
    pub content: u32,
}

pub struct Opened {
    pub id: u64,
    pub texts: Texts,
    pub rows: Rows,
    pub words: Words,
}

impl Opened {
    pub fn document(&self, io: Io<'_>, row: u32) -> Result<Option<ContentHash>, Failure> {
        let Some(span) = self.rows.span(io, row)? else { return Ok(None) };
        Ok(self.texts.content(io, span.content)?.map(|content| content.hash))
    }

    pub fn passages(&self, io: Io<'_>, spans: &[Span]) -> Result<Vec<String>, Failure> {
        let mut texts = Vec::with_capacity(spans.len());
        for run in spans.chunk_by(|one, other| one.content == other.content) {
            let content = run.first().map_or(0, |span| span.content);
            let lines: Vec<u32> = run.iter().map(|span| span.first_line).collect();
            let unders = self.texts.unders(io, content, &lines)?;
            for (cut, under) in passages(&self.texts, io, content, run)?.iter().zip(unders) {
                texts.push(headed(&under, cut));
            }
        }
        Ok(texts)
    }
}

#[derive(Clone)]
pub struct Part {
    pub opened: Arc<Opened>,
    pub dead: Arc<RowSet>,
    pub vectors: Vec<Arc<Vectors>>,
    pub rules: u64,
    pub converts: Vec<Conversion>,
    pub buried: Option<Buried>,
}

impl Part {
    #[must_use]
    pub fn holding(&self, vectors: Vec<Arc<Vectors>>) -> Self {
        Self { vectors, ..self.clone() }
    }
}

pub fn vectorless(part: &Part) -> impl Iterator<Item = u32> + '_ {
    part.vectors.iter().flat_map(|vectors| {
        let blank = (0..vectors.blanks.rows()).filter(|row| vectors.blanks.contains(*row));
        blank.map(|row| vectors.first().saturating_add(row)).filter(|row| !part.dead.contains(*row))
    })
}

pub struct Snapshot {
    manifest: Manifest,
    parts: Vec<Part>,
    catalog: Catalog,
    pages: Pages,
    holds: Holds,
    damaged: Vec<Failure>,
}

struct Salvaged {
    segment: Segment,
    part: Part,
}

impl Snapshot {
    pub fn open(io: Io<'_>, folder: &Path, resumed: Resumed) -> Result<Self, Failure> {
        let Resumed { manifest, lost: unread } = resumed;
        let mut damaged: Vec<Failure> = unread.into_iter().collect();
        let mut live = Manifest { segments: Vec::new(), ..manifest.clone() };
        let mut parts = Vec::new();
        for segment in manifest.segments {
            match salvaged(io, folder, segment, &mut damaged)? {
                Some(kept) => {
                    live.segments.push(kept.segment);
                    parts.push(kept.part);
                }
                None => live.lacking = true,
            }
        }
        let catalog = match looked(|| Catalog::open(io, folder, &live.catalogs, &Catalog::default())) {
            Ok(catalog) => catalog,
            Err(failure) => {
                damaged.push(lost(failure)?);
                live = uncatalogued(live);
                Catalog::default()
            }
        };
        let mut pages = Pages::default();
        for layer in std::mem::take(&mut live.pages) {
            live.pages.push(layer);
            match looked(|| Pages::open(io, folder, &live.pages, &pages)) {
                Ok(opened) => pages = opened,
                Err(failure) => {
                    damaged.push(lost(failure)?);
                    live = without_pages(live, layer.id);
                }
            }
        }
        let holds = holding(io, folder, &mut live, Losses { told: &mut damaged, first: None })?;
        Ok(Self { manifest: live, parts, catalog, pages, holds, damaged })
    }

    pub fn next(&self, io: Io<'_>, folder: &Path, manifest: Manifest) -> Result<Self, Failure> {
        let mut parts = Vec::new();
        for segment in &manifest.segments {
            let held = self.parts.iter().find(|part| part.opened.id == segment.id);
            parts.push(part(io, folder, segment, held)?);
        }
        let catalog = Catalog::open(io, folder, &manifest.catalogs, &self.catalog)?;
        let pages = Pages::open(io, folder, &manifest.pages, &self.pages)?;
        let holds = Holds::open(io, folder, &manifest, &self.holds)?;
        let missed = |lost: &&Failure| owed(&parts, lost).unwrap_or(manifest.lacking);
        let damaged = self.damaged.iter().filter(missed).cloned().collect();
        Ok(Self { manifest, parts, catalog, pages, holds, damaged })
    }

    #[must_use]
    pub const fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    #[must_use]
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    #[must_use]
    pub const fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    #[must_use]
    pub const fn pages(&self) -> &Pages {
        &self.pages
    }

    #[must_use]
    pub const fn holds(&self) -> &Holds {
        &self.holds
    }

    #[must_use]
    pub fn damaged(&self) -> &[Failure] {
        &self.damaged
    }

    pub fn place(&self, io: Io<'_>, content: &ContentHash) -> Result<Option<Seat>, Failure> {
        for (number, part) in self.parts.iter().enumerate().rev() {
            if let Some(found) = part.opened.texts.hashes.find(io, content.bytes())? {
                return Ok(Some(Seat { part: thin(number), content: found }));
            }
        }
        Ok(None)
    }

    pub fn places(&self, io: Io<'_>, content: &ContentHash) -> Result<Vec<Seat>, Failure> {
        let mut places = Vec::new();
        for (number, part) in self.parts.iter().enumerate() {
            places.extend(
                part.opened
                    .texts
                    .hashes
                    .find(io, content.bytes())?
                    .map(|found| Seat { part: thin(number), content: found }),
            );
        }
        Ok(places)
    }
}

pub(crate) fn catalog_of(snapshot: &Snapshot) -> Snapshot {
    let named = &snapshot.manifest;
    let manifest = Manifest { catalogs: named.catalogs.clone(), lacking: named.lacking, ..Manifest::default() };
    let (catalog, damaged) = (snapshot.catalog.clone(), snapshot.damaged.clone());
    Snapshot { manifest, parts: Vec::new(), catalog, pages: Pages::default(), holds: Holds::default(), damaged }
}

pub fn without(snapshot: &Snapshot, io: Io<'_>, folder: &Path, failure: &Failure) -> Result<Option<Snapshot>, Failure> {
    let Some(unusable) = failure.unusable() else { return Ok(None) };
    let named = |name: String| folder.join(name) == unusable;
    let (mut manifest, mut parts) = (snapshot.manifest.clone(), snapshot.parts.clone());
    let (mut catalog, mut pages, mut holds) =
        (snapshot.catalog.clone(), snapshot.pages.clone(), snapshot.holds.clone());
    let mut damaged = snapshot.damaged.clone();
    if let Some(place) = manifest.segments.iter().position(|segment| owns(segment, &named)) {
        manifest.segments.remove(place);
        parts.remove(place);
        manifest.lacking = true;
    } else if manifest.catalogs.iter().any(|layer| named(catalog_name(layer.id))) {
        manifest = uncatalogued(manifest);
        catalog = Catalog::default();
    } else if let Some(layer) = manifest.pages.iter().find(|layer| named(pages_name(layer.id))).copied() {
        manifest = without_pages(manifest, layer.id);
        pages = pages.without(layer.id);
    } else if manifest.holds.iter().any(|held| named(held_name(held.layer.id))) {
        let losses = Losses { told: &mut damaged, first: Some(failure.clone()) };
        holds = holding(io, folder, &mut manifest, losses)?;
        return Ok(Some(Snapshot { manifest, parts, catalog, pages, holds, damaged }));
    } else {
        let mut stripped = false;
        for (segment, part) in manifest.segments.iter_mut().zip(&mut parts) {
            stripped = strip(segment, part, &named) || stripped;
        }
        if !stripped {
            return Ok(None);
        }
    }
    damaged.push(failure.clone());
    Ok(Some(Snapshot { manifest, parts, catalog, pages, holds, damaged }))
}

fn uncatalogued(manifest: Manifest) -> Manifest {
    Manifest { catalogs: Vec::new(), documents: 0, totals: PageTotals::default(), lacking: true, ..manifest }
}

fn without_pages(manifest: Manifest, lost: u64) -> Manifest {
    let pages = manifest.pages.iter().filter(|layer| layer.id != lost).copied().collect();
    Manifest { pages, totals: PageTotals::default(), lacking: true, ..manifest }
}

fn owed(parts: &[Part], lost: &Failure) -> Option<bool> {
    let path = lost.unusable().filter(|path| holds_vectors(path))?;
    let unencoded = |part: &Part| covered(&part.vectors) < part.opened.rows.count();
    let holder = parts.iter().find(|part| holds_vectors_of(part.opened.id, path));
    Some(holder.map_or_else(|| parts.iter().any(unencoded), unencoded))
}

pub(crate) fn recorded(manifest: &Manifest, folder: &Path, path: &Path) -> Option<Imprint> {
    let at = |name: String| folder.join(name) == path;
    let of_segment = |segment: &Segment| {
        let attached = segment.parts.iter().find(|attached| at(vector_name(segment.id, attached.id)));
        let vectors = attached.map(|attached| attached.imprint);
        let dead = segment.dead.filter(|buried| at(dead_name(segment.id, buried.version))).map(|buried| buried.imprint);
        let text = at(text_name(segment.id)).then_some(segment.text);
        let lex = at(lex_name(segment.id)).then_some(segment.lex);
        text.or(lex).or(dead).or(vectors)
    };
    let catalogs = manifest.catalogs.iter().filter(|layer| at(catalog_name(layer.id)));
    let pages = manifest.pages.iter().filter(|layer| at(pages_name(layer.id)));
    let holds = manifest.holds.iter().map(|held| &held.layer).filter(|layer| at(held_name(layer.id)));
    let mut layers = catalogs.chain(pages).chain(holds);
    manifest.segments.iter().find_map(of_segment).or_else(|| layers.next().map(|layer| layer.imprint))
}

fn owns(segment: &Segment, named: &dyn Fn(String) -> bool) -> bool {
    let dead = segment.dead.is_some_and(|buried| named(dead_name(segment.id, buried.version)));
    dead || named(text_name(segment.id)) || named(lex_name(segment.id))
}

fn strip(segment: &mut Segment, part: &mut Part, named: &dyn Fn(String) -> bool) -> bool {
    let shorter = shorten(segment, named);
    part.vectors.retain(|vectors| segment.parts.iter().any(|run| run.id == vectors.id()));
    shorter
}

fn shorten(segment: &mut Segment, lost: &dyn Fn(String) -> bool) -> bool {
    let first = segment.parts.iter().find(|run| lost(vector_name(segment.id, run.id))).map(|run| run.first);
    segment.parts.retain(|run| first.is_none_or(|first| run.first < first));
    first.is_some()
}

fn salvaged(
    io: Io<'_>,
    folder: &Path,
    mut segment: Segment,
    damaged: &mut Vec<Failure>,
) -> Result<Option<Salvaged>, Failure> {
    loop {
        let failure = match looked(|| part(io, folder, &segment, None)) {
            Ok(part) => return Ok(Some(Salvaged { segment, part })),
            Err(failure) => lost(failure)?,
        };
        let shorter = shorten(&mut segment, &|name| failure.unusable() == Some(&folder.join(name)));
        damaged.push(failure);
        if !shorter {
            return Ok(None);
        }
    }
}

fn part(io: Io<'_>, folder: &Path, segment: &Segment, known: Option<&Part>) -> Result<Part, Failure> {
    let (text, lex) = (folder.join(text_name(segment.id)), folder.join(lex_name(segment.id)));
    let opened = match known {
        Some(part) => Arc::clone(&part.opened),
        None => Arc::new(opened(io, segment.id, &text, &lex)?),
    };
    if opened.rows.count() != segment.rows {
        return Err(Failure::Damaged(lex));
    }
    segment.text.admit(opened.texts.container.imprint(), &text)?;
    segment.lex.admit(opened.rows.container.imprint(), &lex)?;
    let dead = match (known, segment.dead) {
        (Some(part), buried) if part.buried == buried => Arc::clone(&part.dead),
        (_, Some(buried)) => {
            Arc::new(dead(io, &folder.join(dead_name(segment.id, buried.version)), buried, segment.rows)?)
        }
        (_, None) => Arc::new(RowSet::empty(segment.rows)),
    };
    let mut vectors = Vec::new();
    for attached in &segment.parts {
        let path = folder.join(vector_name(segment.id, attached.id));
        let held = known.and_then(|part| part.vectors.iter().find(|candidate| candidate.id() == attached.id));
        let file = match held {
            Some(held) => Arc::clone(held),
            None => Arc::new(Vectors::open(io, &path, attached.id)?),
        };
        attached.imprint.admit(file.container.imprint(), &path)?;
        vectors.push(file);
    }
    Ok(Part { opened, dead, vectors, rules: segment.rules, converts: segment.converts.clone(), buried: segment.dead })
}

fn opened(io: Io<'_>, id: u64, text: &Path, lex: &Path) -> Result<Opened, Failure> {
    let words = Arc::new(Container::open(io, lex)?);
    Ok(Opened {
        id,
        texts: Texts::open(io, text)?,
        rows: Rows::open(io, Arc::clone(&words))?,
        words: Words::open(io, words)?,
    })
}

fn dead(io: Io<'_>, path: &Path, buried: Buried, rows: u32) -> Result<RowSet, Failure> {
    let container = Container::open(io, path)?;
    buried.imprint.admit(container.imprint(), path)?;
    let decoded = RowSet::decode(&container.whole(io, "rows")?).map_err(|Damaged| container.damaged())?;
    if decoded.rows() == rows { Ok(decoded) } else { Err(container.damaged()) }
}

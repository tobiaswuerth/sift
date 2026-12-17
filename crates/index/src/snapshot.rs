use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_store::catalog::{self, Entry};
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Manifest, Segment, dead_name, lex_name, text_name, vector_name};

use crate::lexicon::Lexicon;
use crate::texts::Texts;
use crate::vectors::Vectors;

pub struct Opened {
    pub id: u64,
    pub texts: Texts,
    pub lexicon: Lexicon,
}

#[derive(Clone)]
pub struct Part {
    pub opened: Arc<Opened>,
    pub dead: Arc<RowSet>,
    pub vectors: Vec<Arc<Vectors>>,
    version: Option<u64>,
}

pub struct Snapshot {
    manifest: Manifest,
    parts: Vec<Part>,
    catalog: Vec<Entry>,
    places: HashMap<ContentHash, (u32, u32)>,
    holders: HashMap<ContentHash, Vec<u32>>,
}

impl Snapshot {
    pub fn open(io: Io<'_>, folder: &Path, manifest: Manifest) -> Result<Self, Failure> {
        let catalog = catalog::read(io, folder, &manifest)?;
        Self::assembled(io, folder, (manifest, catalog), &[])
    }

    pub fn next(&self, io: Io<'_>, folder: &Path, manifest: Manifest, catalog: Vec<Entry>) -> Result<Self, Failure> {
        Self::assembled(io, folder, (manifest, catalog), &self.parts)
    }

    fn assembled(io: Io<'_>, folder: &Path, state: (Manifest, Vec<Entry>), known: &[Part]) -> Result<Self, Failure> {
        let (manifest, catalog) = state;
        let mut parts = Vec::new();
        let mut places = HashMap::new();
        for segment in &manifest.segments {
            let part = part(io, folder, segment, known.iter().find(|part| part.opened.id == segment.id))?;
            for content in 0..part.opened.texts.count() {
                let hash = part.opened.texts.hash(content).unwrap_or_default();
                places.insert(hash, (thin(parts.len()), content));
            }
            parts.push(part);
        }
        let mut holders: HashMap<ContentHash, Vec<u32>> = HashMap::new();
        for (place, entry) in catalog.iter().enumerate() {
            if let Some(content) = entry.state.content() {
                holders.entry(*content).or_default().push(thin(place));
            }
        }
        Ok(Self { manifest, parts, catalog, places, holders })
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
    pub fn catalog(&self) -> &[Entry] {
        &self.catalog
    }

    #[must_use]
    pub fn position(&self, path: &str) -> Option<usize> {
        self.catalog.binary_search_by(|entry| entry.path.as_str().cmp(path)).ok()
    }

    #[must_use]
    pub fn place(&self, content: &ContentHash) -> Option<(u32, u32)> {
        self.places.get(content).copied()
    }

    #[must_use]
    pub fn paths(&self, content: &ContentHash) -> Vec<&str> {
        let holders = self.holders.get(content).into_iter().flatten();
        let entries = holders.filter_map(|place| self.catalog.get(sift_core::num::at(*place)));
        entries.map(|entry| entry.path.as_str()).collect()
    }
}

fn part(io: Io<'_>, folder: &Path, segment: &Segment, known: Option<&Part>) -> Result<Part, Failure> {
    let opened = match known {
        Some(part) => Arc::clone(&part.opened),
        None => Arc::new(Opened {
            id: segment.id,
            texts: Texts::open(io, &folder.join(text_name(segment.id)))?,
            lexicon: Lexicon::open(io, &folder.join(lex_name(segment.id)))?,
        }),
    };
    let dead = match (known, segment.dead) {
        (Some(part), version) if part.version == version => Arc::clone(&part.dead),
        (_, Some(version)) => Arc::new(dead(io, &folder.join(dead_name(segment.id, version)), segment.rows)?),
        (_, None) => Arc::new(RowSet::empty(segment.rows)),
    };
    let mut vectors = Vec::new();
    for attached in &segment.parts {
        let held = known.and_then(|part| part.vectors.iter().find(|vectors| vectors.id == attached.id));
        vectors.push(match held {
            Some(held) => Arc::clone(held),
            None => Arc::new(Vectors::open(io, &folder.join(vector_name(segment.id, attached.id)), attached.id)?),
        });
    }
    Ok(Part { opened, dead, vectors, version: segment.dead })
}

fn dead(io: Io<'_>, path: &Path, rows: u32) -> Result<RowSet, Failure> {
    let container = Container::open(io, path)?;
    let decoded = RowSet::decode(&container.whole(io, "rows")?).ok();
    decoded.filter(|dead| dead.rows() == rows).ok_or_else(|| container.damaged())
}

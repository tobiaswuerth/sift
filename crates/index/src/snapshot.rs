use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_store::catalog::Catalog;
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
    catalog: Catalog,
}

impl Snapshot {
    pub fn open(io: Io<'_>, folder: &Path, manifest: Manifest) -> Result<Self, Failure> {
        Self::assembled(io, folder, manifest, None)
    }

    pub fn next(&self, io: Io<'_>, folder: &Path, manifest: Manifest) -> Result<Self, Failure> {
        Self::assembled(io, folder, manifest, Some(self))
    }

    fn assembled(io: Io<'_>, folder: &Path, manifest: Manifest, known: Option<&Self>) -> Result<Self, Failure> {
        let mut parts = Vec::new();
        for segment in &manifest.segments {
            let held = known.and_then(|known| known.parts.iter().find(|part| part.opened.id == segment.id));
            parts.push(part(io, folder, segment, held)?);
        }
        let catalog =
            Catalog::open(io, folder, &manifest.catalogs, known.map_or(&Catalog::default(), |known| &known.catalog))?;
        Ok(Self { manifest, parts, catalog })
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
    pub fn place(&self, content: &ContentHash) -> Option<(u32, u32)> {
        let mut found = self.parts.iter().enumerate().rev();
        found.find_map(|(number, part)| Some((thin(number), part.opened.texts.find(content)?)))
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

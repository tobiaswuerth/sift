use std::path::Path;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::rows::RowSet;
use sift_core::text::headed;
use sift_core::wire::Damaged;
use sift_store::catalog::Catalog;
use sift_store::container::Container;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Buried, Manifest, Segment, dead_name, lex_name, text_name, vector_name};

use crate::rows::{Place, Rows};
use crate::texts::Texts;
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
    pub fn passages(&self, io: Io<'_>, places: &[Place]) -> Result<Vec<String>, Failure> {
        let mut texts = Vec::with_capacity(places.len());
        for run in places.chunk_by(|one, other| one.content == other.content) {
            let content = run.first().map_or(0, |place| place.content);
            let lines: Vec<u32> = run.iter().map(|place| place.first_line).collect();
            for (place, under) in run.iter().zip(self.texts.unders(io, content, &lines)?) {
                texts.push(headed(&under, &self.texts.passage(io, *place)?.join("\n")));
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
    pub buried: Option<Buried>,
}

impl Part {
    #[must_use]
    pub fn holding(&self, vectors: Vec<Arc<Vectors>>) -> Self {
        Self { vectors, ..self.clone() }
    }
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
        let empty = Catalog::default();
        let catalog = Catalog::open(io, folder, &manifest.catalogs, known.map_or(&empty, |known| &known.catalog))?;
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

fn part(io: Io<'_>, folder: &Path, segment: &Segment, known: Option<&Part>) -> Result<Part, Failure> {
    let (text, lex) = (folder.join(text_name(segment.id)), folder.join(lex_name(segment.id)));
    let opened = match known {
        Some(part) => Arc::clone(&part.opened),
        None => Arc::new(opened(io, segment.id, &text, &lex)?),
    };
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
    Ok(Part { opened, dead, vectors, rules: segment.rules, buried: segment.dead })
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

use sift_core::hash::{ContentHash, checksum};
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attached {
    pub id: u64,
    pub first: u32,
    pub rows: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Segment {
    pub id: u64,
    pub rows: u32,
    pub dead: Option<u64>,
    pub parts: Vec<Attached>,
    pub rules: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub number: u64,
    pub source: String,
    pub next: u64,
    pub encoder: Option<ContentHash>,
    pub segments: Vec<Segment>,
    pub catalogs: Vec<u64>,
    pub documents: u64,
    pub format: u64,
}

pub const FORMAT: u64 = 2;

impl Manifest {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.byte(0);
        writer.number(self.format);
        writer.number(self.number);
        writer.text(&self.source);
        writer.number(self.next);
        writer.bytes(self.encoder.as_ref().map_or(&[][..], |encoder| encoder.bytes().as_slice()));
        writer.number(wide(self.segments.len()));
        for segment in &self.segments {
            writer.number(segment.id);
            writer.number(u64::from(segment.rows));
            writer.number(segment.dead.map_or(0, |version| version.saturating_add(1)));
            writer.number(wide(segment.parts.len()));
            for part in &segment.parts {
                writer.number(part.id);
                writer.number(u64::from(part.first));
                writer.number(u64::from(part.rows));
            }
            writer.number(segment.rules);
        }
        writer.number(wide(self.catalogs.len()));
        for catalog in &self.catalogs {
            writer.number(*catalog);
        }
        writer.number(self.documents);
        let mut bytes = writer.finish();
        bytes.extend_from_slice(&checksum(&bytes).to_le_bytes());
        bytes
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Damaged> {
        let (body, sum) = bytes.split_last_chunk::<8>().ok_or(Damaged)?;
        if checksum(body) != u64::from_le_bytes(*sum) {
            return Err(Damaged);
        }
        let mut reader = Reader::new(body);
        if body.first() != Some(&0) {
            let (number, source, next) = (reader.number()?, reader.text()?.to_owned(), reader.number()?);
            return Ok(Self { number, source, next, ..Self::default() });
        }
        let format = reader.byte().and_then(|_| reader.number())?;
        let (number, source, next) = (reader.number()?, reader.text()?.to_owned(), reader.number()?);
        let encoder = match reader.bytes()? {
            [] => None,
            held => Some(content(held)?),
        };
        let mut segments = Vec::new();
        for _ in 0..reader.number()? {
            let (id, rows, dead) = (reader.number()?, reader.small()?, reader.number()?);
            let mut parts = Vec::new();
            for _ in 0..reader.number()? {
                parts.push(Attached { id: reader.number()?, first: reader.small()?, rows: reader.small()? });
            }
            segments.push(Segment { id, rows, dead: dead.checked_sub(1), parts, rules: reader.number()? });
        }
        let mut catalogs = Vec::new();
        for _ in 0..reader.number()? {
            catalogs.push(reader.number()?);
        }
        let documents = reader.number()?;
        let manifest = Self { number, source, next, encoder, segments, catalogs, documents, format };
        if reader.is_empty() { Ok(manifest) } else { Err(Damaged) }
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut names = vec![name(self.number)];
        for segment in &self.segments {
            names.push(text_name(segment.id));
            names.push(lex_name(segment.id));
            names.extend(segment.dead.map(|version| dead_name(segment.id, version)));
            names.extend(segment.parts.iter().map(|part| vector_name(segment.id, part.id)));
        }
        names.extend(self.catalogs.iter().map(|id| catalog_name(*id)));
        names
    }
}

pub(crate) fn content(bytes: &[u8]) -> Result<ContentHash, Damaged> {
    <[u8; 32]>::try_from(bytes).map_or(Err(Damaged), |array| Ok(ContentHash::from_bytes(array)))
}

#[must_use]
pub fn name(number: u64) -> String {
    format!("MANIFEST-{number}")
}

#[must_use]
pub fn text_name(id: u64) -> String {
    format!("seg/{id}.text")
}

#[must_use]
pub fn lex_name(id: u64) -> String {
    format!("seg/{id}.lex")
}

#[must_use]
pub fn dead_name(id: u64, version: u64) -> String {
    format!("seg/{id}.dead-{version}")
}

#[must_use]
pub fn vector_name(id: u64, part: u64) -> String {
    format!("seg/{id}.vec-{part}")
}

#[must_use]
pub fn catalog_name(id: u64) -> String {
    format!("catalog/{id}")
}

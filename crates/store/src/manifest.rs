use std::path::Path;

use sift_core::hash::{ContentHash, checksum};
use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer, flag};

use crate::container::Imprint;
use crate::totals::{PageSum, PageTotals, read_sum, read_totals, write_sum, write_totals};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attached {
    pub id: u64,
    pub first: u32,
    pub rows: u32,
    pub imprint: Imprint,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Buried {
    pub version: u64,
    pub imprint: Imprint,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Conversion {
    pub name: String,
    pub version: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Segment {
    pub id: u64,
    pub rows: u32,
    pub text: Imprint,
    pub lex: Imprint,
    pub dead: Option<Buried>,
    pub parts: Vec<Attached>,
    pub rules: u64,
    pub converts: Vec<Conversion>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Layered {
    pub id: u64,
    pub imprint: Imprint,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HeldLayer {
    pub layer: Layered,
    pub standing: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub number: u64,
    pub source: String,
    pub next: u64,
    pub encoder: Option<ContentHash>,
    pub segments: Vec<Segment>,
    pub catalogs: Vec<Layered>,
    pub documents: u64,
    pub pages: Vec<Layered>,
    pub totals: PageTotals,
    pub holds: Vec<HeldLayer>,
    pub listed: PageSum,
    pub format: u64,
    pub lacking: bool,
}

pub const FORMAT: u64 = 21;

fn imprint(writer: &mut Writer, imprint: Imprint) {
    writer.number(imprint.length);
    writer.long(imprint.identity);
}

fn imprinted(reader: &mut Reader<'_>) -> Result<Imprint, Damaged> {
    Ok(Imprint { length: reader.number()?, identity: reader.long()? })
}

fn segment(writer: &mut Writer, segment: &Segment) {
    writer.number(segment.id);
    writer.number(u64::from(segment.rows));
    imprint(writer, segment.text);
    imprint(writer, segment.lex);
    match segment.dead {
        Some(buried) => {
            writer.number(buried.version.saturating_add(1));
            imprint(writer, buried.imprint);
        }
        None => writer.number(0),
    }
    writer.number(wide(segment.parts.len()));
    for part in &segment.parts {
        writer.number(part.id);
        writer.number(u64::from(part.first));
        writer.number(u64::from(part.rows));
        imprint(writer, part.imprint);
    }
    writer.number(segment.rules);
    writer.number(wide(segment.converts.len()));
    for conversion in &segment.converts {
        writer.text(&conversion.name);
        writer.number(conversion.version);
    }
}

fn segmented(reader: &mut Reader<'_>) -> Result<Segment, Damaged> {
    let (id, rows) = (reader.number()?, reader.small()?);
    let (text, lex) = (imprinted(reader)?, imprinted(reader)?);
    let dead = match reader.number()?.checked_sub(1) {
        Some(version) => Some(Buried { version, imprint: imprinted(reader)? }),
        None => None,
    };
    let mut parts = Vec::new();
    for _ in 0..reader.number()? {
        let (part, first, held) = (reader.number()?, reader.small()?, reader.small()?);
        parts.push(Attached { id: part, first, rows: held, imprint: imprinted(reader)? });
    }
    let rules = reader.number()?;
    let mut converts = Vec::new();
    for _ in 0..reader.number()? {
        converts.push(Conversion { name: reader.text()?.to_owned(), version: reader.number()? });
    }
    Ok(Segment { id, rows, text, lex, dead, parts, rules, converts })
}

fn write_layers(writer: &mut Writer, layers: &[Layered]) {
    writer.number(wide(layers.len()));
    for layer in layers {
        writer.number(layer.id);
        imprint(writer, layer.imprint);
    }
}

fn read_layers(reader: &mut Reader<'_>) -> Result<Vec<Layered>, Damaged> {
    let mut layers = Vec::new();
    for _ in 0..reader.number()? {
        layers.push(Layered { id: reader.number()?, imprint: imprinted(reader)? });
    }
    Ok(layers)
}

fn write_holds(writer: &mut Writer, holds: &[HeldLayer]) {
    writer.number(wide(holds.len()));
    for HeldLayer { layer, standing } in holds {
        writer.number(layer.id);
        imprint(writer, layer.imprint);
        writer.number(*standing);
    }
}

fn read_holds(reader: &mut Reader<'_>) -> Result<Vec<HeldLayer>, Damaged> {
    let mut holds = Vec::new();
    for _ in 0..reader.number()? {
        let layer = Layered { id: reader.number()?, imprint: imprinted(reader)? };
        holds.push(HeldLayer { layer, standing: reader.number()? });
    }
    Ok(holds)
}

impl Manifest {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.byte(0);
        writer.number(self.format);
        writer.number(self.number);
        writer.text(&self.source);
        writer.number(self.next);
        write_optional_hash(&mut writer, self.encoder.as_ref());
        writer.number(wide(self.segments.len()));
        self.segments.iter().for_each(|held| segment(&mut writer, held));
        write_layers(&mut writer, &self.catalogs);
        writer.number(self.documents);
        write_layers(&mut writer, &self.pages);
        write_totals(&mut writer, &self.totals);
        write_holds(&mut writer, &self.holds);
        write_sum(&mut writer, self.listed);
        writer.byte(u8::from(self.lacking));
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
        let format = if body.first() == Some(&0) { reader.byte().and_then(|_| reader.number())? } else { 0 };
        let (number, source, next) = (reader.number()?, reader.text()?.to_owned(), reader.number()?);
        let head = Self { number, source, next, format, ..Self::default() };
        let known = format == FORMAT;
        if known { head.filled(&mut reader) } else { Ok(head) }
    }

    fn filled(self, reader: &mut Reader<'_>) -> Result<Self, Damaged> {
        let encoder = read_optional_hash(reader)?;
        let mut segments = Vec::new();
        for _ in 0..reader.number()? {
            segments.push(segmented(reader)?);
        }
        let (catalogs, documents) = (read_layers(reader)?, reader.number()?);
        let (pages, totals) = (read_layers(reader)?, read_totals(reader)?);
        let (holds, listed) = (read_holds(reader)?, read_sum(reader)?);
        let lacking = flag(reader)?;
        let manifest = Self { encoder, segments, catalogs, documents, pages, totals, holds, listed, lacking, ..self };
        if reader.is_empty() { Ok(manifest) } else { Err(Damaged) }
    }

    #[must_use]
    pub fn names(&self) -> Vec<String> {
        let mut names = vec![name(self.number)];
        for segment in &self.segments {
            names.push(text_name(segment.id));
            names.push(lex_name(segment.id));
            names.extend(segment.dead.map(|buried| dead_name(segment.id, buried.version)));
            names.extend(segment.parts.iter().map(|part| vector_name(segment.id, part.id)));
        }
        names.extend(self.catalogs.iter().map(|layer| catalog_name(layer.id)));
        names.extend(self.pages.iter().map(|layer| pages_name(layer.id)));
        names.extend(self.holds.iter().map(|held| held_name(held.layer.id)));
        names
    }
}

pub(crate) const HASH_LENGTH: usize = 32;

pub(crate) fn read_hash(reader: &mut Reader<'_>) -> Result<ContentHash, Damaged> {
    hash_of(reader.raw(HASH_LENGTH)?)
}

pub(crate) fn write_optional_hash(writer: &mut Writer, hash: Option<&ContentHash>) {
    writer.bytes(hash.map_or(&[][..], |hash| hash.bytes().as_slice()));
}

pub(crate) fn read_optional_hash(reader: &mut Reader<'_>) -> Result<Option<ContentHash>, Damaged> {
    match reader.bytes()? {
        [] => Ok(None),
        written => hash_of(written).map(Some),
    }
}

fn hash_of(bytes: &[u8]) -> Result<ContentHash, Damaged> {
    <[u8; HASH_LENGTH]>::try_from(bytes).map_or(Err(Damaged), |array| Ok(ContentHash::from_bytes(array)))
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
pub fn holds_vectors(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().contains(".vec-"))
}

#[must_use]
pub fn holds_vectors_of(id: u64, path: &Path) -> bool {
    path.file_name().is_some_and(|name| name.to_string_lossy().starts_with(&format!("{id}.vec-")))
}

#[must_use]
pub fn catalog_name(id: u64) -> String {
    format!("catalog/{id}")
}

#[must_use]
pub fn pages_name(id: u64) -> String {
    format!("pages/{id}")
}

#[must_use]
pub fn held_name(id: u64) -> String {
    format!("held/{id}")
}

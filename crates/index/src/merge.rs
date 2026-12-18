use std::ops::Range;
use std::sync::Arc;

use sift_core::num::{at, wide};
use sift_core::rows::{Ranks, RowSet};
use sift_store::container::Packer;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{lex_name, text_name, vector_name};

use crate::collection::Collection;
use crate::lex::LexWriter;
use crate::rows::Place;
use crate::scan::covered;
use crate::segment::{LEX_SPOOLS, TEXT_SPOOLS};
use crate::snapshot::Part;
use crate::sorted::{self, Sorted};
use crate::text::TextWriter;
use crate::vectors::{Extent, Vectors, head};

const MERGE_STEP: u32 = 1 << 13;

pub struct Kept {
    dead: Arc<RowSet>,
    dead_before: Ranks,
    rows: u32,
    dropped: RowSet,
    dropped_before: Ranks,
    contents: u32,
}

impl Kept {
    fn all(part: &Part) -> Self {
        let (dead, dropped) = (RowSet::empty(part.dead.rows()), RowSet::empty(part.opened.texts.count()));
        let (dead_before, dropped_before) = (Ranks::of(&dead), Ranks::of(&dropped));
        Self { dead: Arc::new(dead), dead_before, rows: 0, dropped, dropped_before, contents: 0 }
    }

    #[must_use]
    pub fn row(&self, row: u32) -> Option<u32> {
        (!self.dead.contains(row)).then(|| self.rows + row - self.dead_before.before(&self.dead, row))
    }

    fn content(&self, content: u32) -> Option<u32> {
        let before = self.dropped_before.before(&self.dropped, content);
        (!self.dropped.contains(content)).then(|| self.contents + content - before)
    }
}

#[derive(Clone, Copy)]
pub struct Target {
    pub segment: u64,
    pub vectors: u64,
}

pub struct Merged {
    pub rows: u32,
    pub contents: u32,
    pub encoded: bool,
    pub kept: Vec<Kept>,
}

#[derive(Clone, Copy)]
enum Column {
    Bits,
    Codes,
}

impl Column {
    const fn tag(self) -> &'static str {
        match self {
            Self::Bits => "bits",
            Self::Codes => "codes",
        }
    }

    fn size(self, width: u32) -> usize {
        match self {
            Self::Bits => at(width).div_ceil(8),
            Self::Codes => at(width),
        }
    }

    fn read(self, vectors: &Vectors, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        match self {
            Self::Bits => vectors.bits(io, rows),
            Self::Codes => vectors.codes(io, rows),
        }
    }
}

struct Merge<'a> {
    collection: &'a Collection,
    io: Io<'a>,
    parts: &'a [&'a Part],
    kept: Vec<Kept>,
}

pub fn merged(collection: &Collection, parts: &[&Part], target: Target) -> Result<Merged, Failure> {
    let io = collection.bulk();
    let merge = Merge { collection, io, parts, kept: kept(io, parts)? };
    let contents = merge.texts(target.segment)?;
    let rows = merge.words(target.segment)?;
    let width = parts.iter().find_map(|part| part.vectors.first()).map(|vectors| vectors.width);
    let whole = parts.iter().all(|part| {
        covered(&part.vectors) == part.opened.rows.count() && part.vectors.iter().all(|held| Some(held.width) == width)
    });
    let encoded = match width.filter(|_| whole && rows > 0) {
        Some(width) => {
            let name = vector_name(target.segment, target.vectors);
            merge.vectors(&name, Extent { first: 0, rows, width }).map(|()| true)?
        }
        None => false,
    };
    Ok(Merged { rows, contents, encoded, kept: merge.kept })
}

pub fn join(collection: &Collection, part: &Part, name: &str, span: Extent) -> Result<(), Failure> {
    Merge { collection, io: collection.bulk(), parts: &[part], kept: vec![Kept::all(part)] }.vectors(name, span)
}

fn kept(io: Io<'_>, parts: &[&Part]) -> Result<Vec<Kept>, Failure> {
    let mut all = Vec::new();
    let (mut rows, mut contents) = (0_u32, 0_u32);
    for part in parts {
        let table = &part.opened.rows;
        let mut dropped = RowSet::empty(part.opened.texts.count());
        let mut before = None;
        for from in (0..table.count()).step_by(at(MERGE_STEP)) {
            for (row, place) in (from..).zip(table.places(io, from..from.saturating_add(MERGE_STEP))?) {
                if before.replace(place.content) != Some(place.content) && part.dead.contains(row) {
                    dropped.insert(place.content);
                }
            }
        }
        let (dead_before, dropped_before) = (Ranks::of(&part.dead), Ranks::of(&dropped));
        let (live, held) = (table.count() - part.dead.count(), part.opened.texts.count() - dropped.count());
        all.push(Kept { dead: Arc::clone(&part.dead), dead_before, rows, dropped, dropped_before, contents });
        (rows, contents) = (rows + live, contents + held);
    }
    Ok(all)
}

impl Merge<'_> {
    fn sources(&self) -> impl Iterator<Item = (&Part, &Kept)> {
        self.parts.iter().copied().zip(&self.kept)
    }

    fn texts(&self, id: u64) -> Result<u32, Failure> {
        let (name, files) = (text_name(id), self.collection.files());
        let mut writer = TextWriter::begin(files.draft(&name)?, files.spools(&name, TEXT_SPOOLS), self.io.deadline)?;
        for (part, kept) in self.sources() {
            let texts = &part.opened.texts;
            for content in (0..texts.count()).filter(|content| !kept.dropped.contains(*content)) {
                writer.copy(&texts.raw(self.io, content)?)?;
            }
        }
        let contents = writer.count();
        let mut ordered = writer.indexed()?;
        let tables: Vec<&Sorted<32>> = self.parts.iter().map(|part| &part.opened.texts.hashes).collect();
        sorted::merged(self.io, &tables, &|part, content| self.kept.get(part)?.content(content), &mut ordered)?;
        ordered.finish()?;
        files.promote(&name)?;
        Ok(contents)
    }

    fn words(&self, id: u64) -> Result<u32, Failure> {
        let (name, files) = (lex_name(id), self.collection.files());
        let mut writer = LexWriter::begin(files.draft(&name)?, files.spools(&name, LEX_SPOOLS), self.io.deadline)?;
        let rows = self.rows(&mut writer)?;
        self.lists(&mut writer)?;
        let mut ordered = writer.keyed()?;
        let tables: Vec<&Sorted<16>> = self.parts.iter().map(|part| &part.opened.rows.keys).collect();
        sorted::merged(self.io, &tables, &|part, row| self.kept.get(part)?.row(row), &mut ordered)?;
        ordered.finish()?;
        files.promote(&name)?;
        Ok(rows)
    }

    fn rows(&self, writer: &mut LexWriter<'_>) -> Result<u32, Failure> {
        let mut written = 0;
        for (part, kept) in self.sources() {
            let table = &part.opened.rows;
            for from in (0..table.count()).step_by(at(MERGE_STEP)) {
                for (row, (place, key)) in (from..).zip(table.keyed(self.io, from..from.saturating_add(MERGE_STEP))?) {
                    if let (Some(_), Some(content)) = (kept.row(row), kept.content(place.content)) {
                        writer.row(&Place { content, ..place }, &key)?;
                        written += 1;
                    }
                }
            }
        }
        Ok(written)
    }

    fn lists(&self, writer: &mut LexWriter<'_>) -> Result<(), Failure> {
        let mut cursors: Vec<_> = self.parts.iter().map(|part| part.opened.words.terms()).collect();
        loop {
            let mut least: Option<String> = None;
            for cursor in &mut cursors {
                if let Some(term) = cursor.peek(self.io)?
                    && least.as_ref().is_none_or(|least| term.text < *least)
                {
                    least = Some(term.text.clone());
                }
            }
            let Some(least) = least else { return Ok(()) };
            writer.term(&least)?;
            for (cursor, (part, kept)) in cursors.iter_mut().zip(self.sources()) {
                let Some(term) = cursor.take(&least) else { continue };
                for (row, impact) in part.opened.words.listed(self.io, &term)?.pairs() {
                    if let Some(row) = kept.row(row) {
                        writer.posting(row, impact)?;
                    }
                }
            }
        }
    }

    fn vectors(&self, name: &str, span: Extent) -> Result<(), Failure> {
        let files = self.collection.files();
        let mut packer = Packer::begin(files.draft(name)?, "head")?;
        packer.write(&head(span))?;
        for column in [Column::Bits, Column::Codes] {
            packer.section(column.tag())?;
            for (part, kept) in self.sources() {
                let mut held: Vec<&Arc<Vectors>> = part.vectors.iter().collect();
                held.sort_by_key(|vectors| vectors.first);
                for vectors in held {
                    self.carry(&mut packer, vectors, kept, column)?;
                }
            }
            if packer.written() != u64::from(span.rows) * wide(column.size(span.width)) {
                let reason = "the vectors of the segments to merge do not cover their rows".to_owned();
                return Err(Failure::Refused { path: self.collection.folder().join(name), reason });
            }
        }
        packer.finish()?;
        files.promote(name)
    }

    fn carry(&self, packer: &mut Packer, vectors: &Vectors, kept: &Kept, column: Column) -> Result<(), Failure> {
        let size = column.size(vectors.width).max(1);
        for from in (0..vectors.rows).step_by(at(MERGE_STEP)) {
            let bytes = column.read(vectors, self.io, from..vectors.rows.min(from.saturating_add(MERGE_STEP)))?;
            for (local, row) in (from..).zip(bytes.chunks(size)) {
                if kept.row(vectors.first + local).is_some() {
                    packer.write(row)?;
                }
            }
        }
        Ok(())
    }
}

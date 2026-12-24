use std::collections::BTreeSet;
use std::sync::Arc;

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_core::rows::{Ranks, RowSet, absent};
use sift_store::container::Imprint;
use sift_store::failure::Failure;
use sift_store::files::Io;
use sift_store::manifest::{Attached, Conversion, Segment, lex_name, text_name, vector_name};

use crate::carry::{Haul, Lot};
use crate::collection::Collection;
use crate::column_write::{ColumnSections, ColumnsBuilder};
use crate::columns::ColumnRow;
use crate::lex::{LexWriter, Marking};
use crate::rows::Span;
use crate::scan::covered;
use crate::segment::{COLUMN_SPOOLS, LEX_SPOOLS, TEXT_SPOOLS};
use crate::snapshot::{Part, Snapshot};
use crate::sorted::{self, Sorted};
use crate::text::TextWriter;
use crate::vectors::{Extent, Vectors};
use crate::words::Terms;

const MERGE_STEP: u32 = 1 << 13;

pub struct Kept {
    dead: Arc<RowSet>,
    dead_before: Ranks,
    rows: u32,
    dropped: RowSet,
    dropped_before: Ranks,
    contents: u32,
    bare: Vec<ContentHash>,
    beside: Vec<ContentHash>,
}

impl Kept {
    fn all(part: &Part) -> Self {
        let (dead, dropped) = (RowSet::empty(part.dead.rows()), RowSet::empty(part.opened.texts.count));
        let (dead_before, dropped_before) = (Ranks::of(&dead), Ranks::of(&dropped));
        let (bare, beside) = (Vec::new(), Vec::new());
        Self { dead: Arc::new(dead), dead_before, rows: 0, dropped, dropped_before, contents: 0, bare, beside }
    }

    #[must_use]
    pub fn bare(&self) -> &[ContentHash] {
        &self.bare
    }

    #[must_use]
    pub fn beside(&self) -> &[ContentHash] {
        &self.beside
    }

    #[must_use]
    pub fn row(&self, row: u32) -> Option<u32> {
        (row < self.dead.rows() && !self.dead.contains(row))
            .then(|| self.rows.saturating_add(row).saturating_sub(self.dead_before.before(&self.dead, row)))
    }

    fn content(&self, content: u32) -> Option<u32> {
        let before = self.dropped_before.before(&self.dropped, content);
        (!self.dropped.contains(content)).then(|| self.contents.saturating_add(content).saturating_sub(before))
    }
}

#[derive(Clone, Copy)]
pub struct Target {
    pub segment: u64,
    pub vectors: u64,
}

pub struct Merged {
    pub segment: Segment,
    pub contents: u32,
    pub kept: Vec<Kept>,
}

struct Filed {
    count: u32,
    imprint: Imprint,
}

struct Donor<'a> {
    part: &'a Part,
    kept: &'a Kept,
}

struct Merge<'a> {
    collection: &'a Collection,
    io: Io<'a>,
    parts: &'a [&'a Part],
    kept: Vec<Kept>,
}

pub fn merged(
    collection: &Collection,
    parts: &[&Part],
    target: Target,
    rested: &BTreeSet<ContentHash>,
) -> Result<Merged, Failure> {
    let io = collection.bulk();
    let kept = Winnowing { io, parts, snapshot: &collection.snapshot(), rested }.kept()?;
    let merge = Merge { collection, io, parts, kept };
    let texts = merge.texts(target.segment)?;
    let words = merge.words(target.segment)?;
    let rows = words.count;
    let width = parts.iter().find_map(|part| part.vectors.first()).map(|vectors| vectors.width());
    let whole = parts.iter().all(|part| {
        covered(&part.vectors) == part.opened.rows.count()
            && part.vectors.iter().all(|held| Some(held.width()) == width)
    });
    let rules = parts.first().map_or(0, |part| part.rules);
    let converts: Vec<Conversion> = parts.first().map_or_else(Vec::new, |part| part.converts.clone());
    let (text, lex) = (texts.imprint, words.imprint);
    let mut segment = Segment { id: target.segment, rows, text, lex, rules, converts, ..Segment::default() };
    if let Some(width) = width.filter(|_| whole && rows > 0) {
        let name = vector_name(target.segment, target.vectors);
        let imprint = merge.haul().vectors(&name, Extent { first: 0, rows, width })?;
        segment.parts.push(Attached { id: target.vectors, first: 0, rows, imprint });
    }
    Ok(Merged { segment, contents: texts.count, kept: merge.kept })
}

pub fn join(collection: &Collection, part: &Part, name: &str, span: Extent) -> Result<Imprint, Failure> {
    Merge { collection, io: collection.bulk(), parts: &[part], kept: vec![Kept::all(part)] }.haul().vectors(name, span)
}

struct Unneeded<'a> {
    part: &'a Part,
    dropped: RowSet,
    bare: Vec<ContentHash>,
    beside: Vec<ContentHash>,
}

impl Unneeded<'_> {
    fn leaves(&self, io: Io<'_>, content: &ContentHash) -> Result<bool, Failure> {
        let found = self.part.opened.texts.hashes.find(io, content.bytes())?;
        Ok(found.is_some_and(|number| !self.dropped.contains(number)))
    }
}

pub fn wanted(
    io: Io<'_>,
    content: &ContentHash,
    snapshot: &Snapshot,
    rested: &BTreeSet<ContentHash>,
) -> Result<bool, Failure> {
    let known = snapshot.manifest().lacking || rested.contains(content);
    Ok(known || !snapshot.catalog().holders(io, content, 1)?.is_empty())
}

struct Passaged {
    dropped: RowSet,
    met: RowSet,
}

fn passaged(io: Io<'_>, part: &Part) -> Result<Passaged, Failure> {
    let (table, count) = (&part.opened.rows, part.opened.texts.count);
    let (mut dropped, mut met) = (RowSet::empty(count), RowSet::empty(count));
    for from in (0..table.count()).step_by(at(MERGE_STEP)) {
        for (row, span) in (from..).zip(table.spans(io, from..from.saturating_add(MERGE_STEP))?) {
            if !met.contains(span.content) && part.dead.contains(row) {
                dropped.insert(span.content);
            }
            met.insert(span.content);
        }
    }
    Ok(Passaged { dropped, met })
}

fn carries(io: Io<'_>, part: &Part, content: &ContentHash) -> Result<bool, Failure> {
    let Some(number) = part.opened.texts.hashes.find(io, content.bytes())? else { return Ok(false) };
    Ok(part.opened.rows.rows_of(io, number)?.next().is_none_or(|row| !part.dead.contains(row)))
}

pub fn carried_after(
    io: Io<'_>,
    content: &ContentHash,
    snapshot: &Snapshot,
    part: &Part,
    merged: &[&Part],
) -> Result<bool, Failure> {
    let after = snapshot.parts().iter().skip_while(|held| held.opened.id != part.opened.id);
    for other in after.filter(|held| merged.iter().all(|merged| merged.opened.id != held.opened.id)) {
        if carries(io, other, content)? {
            return Ok(true);
        }
    }
    Ok(false)
}

struct Winnowing<'a> {
    io: Io<'a>,
    parts: &'a [&'a Part],
    snapshot: &'a Snapshot,
    rested: &'a BTreeSet<ContentHash>,
}

impl<'a> Winnowing<'a> {
    fn unneeded(&self, part: &'a Part, newer: &[Unneeded<'_>]) -> Result<Unneeded<'a>, Failure> {
        let (io, texts) = (self.io, &part.opened.texts);
        let Passaged { mut dropped, met } = passaged(io, part)?;
        let (mut bare, mut beside) = (Vec::new(), Vec::new());
        for number in absent(&met) {
            let hash = texts.content(io, number)?.ok_or_else(|| texts.container.damaged())?.hash;
            if !wanted(io, &hash, self.snapshot, self.rested)? {
                bare.push(hash);
            } else if carried_after(io, &hash, self.snapshot, part, self.parts)? {
                beside.push(hash);
            } else if !newer.iter().try_fold(false, |left, one| Ok(left || one.leaves(io, &hash)?))? {
                continue;
            }
            dropped.insert(number);
        }
        Ok(Unneeded { part, dropped, bare, beside })
    }

    fn kept(&self) -> Result<Vec<Kept>, Failure> {
        let mut newest_first = Vec::new();
        for part in self.parts.iter().rev() {
            newest_first.push(self.unneeded(part, &newest_first)?);
        }
        let mut all = Vec::new();
        let (mut rows, mut contents) = (0_u32, 0_u32);
        for Unneeded { part, dropped, bare, beside } in newest_first.into_iter().rev() {
            let (dead_before, dropped_before) = (Ranks::of(&part.dead), Ranks::of(&dropped));
            let live = part.opened.rows.count().saturating_sub(part.dead.count());
            let held = part.opened.texts.count.saturating_sub(dropped.count());
            let dead = Arc::clone(&part.dead);
            all.push(Kept { dead, dead_before, rows, dropped, dropped_before, contents, bare, beside });
            (rows, contents) = (rows.saturating_add(live), contents.saturating_add(held));
        }
        Ok(all)
    }
}

fn copy_rows(io: Io<'_>, writer: &mut LexWriter<'_>, source: &Donor<'_>) -> Result<u32, Failure> {
    let table = &source.part.opened.rows;
    let mut written = 0_u32;
    for from in (0..table.count()).step_by(at(MERGE_STEP)) {
        for (row, held) in (from..).zip(table.keyed(io, from..from.saturating_add(MERGE_STEP))?) {
            if let (Some(_), Some(content)) = (source.kept.row(row), source.kept.content(held.span.content)) {
                writer.row(&Span { content, ..held.span }, &held.touched, &held.key, Marking::from(held.marked))?;
                written = written.saturating_add(1);
            }
        }
    }
    Ok(written)
}

impl Merge<'_> {
    fn sources(&self) -> impl Iterator<Item = Donor<'_>> {
        self.parts.iter().copied().zip(&self.kept).map(|(part, kept)| Donor { part, kept })
    }

    fn texts(&self, id: u64) -> Result<Filed, Failure> {
        let (name, files) = (text_name(id), self.collection.files());
        let mut writer = TextWriter::begin(files.draft(&name)?, files.spools(&name, TEXT_SPOOLS), self.io.deadline)?;
        for source in self.sources() {
            let texts = &source.part.opened.texts;
            for content in (0..texts.count).filter(|content| !source.kept.dropped.contains(*content)) {
                writer.copy(&texts.raw(self.io, content)?)?;
            }
        }
        let count = writer.count();
        let mut ordered = writer.indexed()?;
        let tables: Vec<&Sorted<32>> = self.parts.iter().map(|part| &part.opened.texts.hashes).collect();
        sorted::merge(self.io, &tables, &|part, content| self.kept.get(part)?.content(content), &mut ordered)?;
        let imprint = ordered.finish()?;
        files.promote(&name)?;
        Ok(Filed { count, imprint })
    }

    fn words(&self, id: u64) -> Result<Filed, Failure> {
        let (name, files) = (lex_name(id), self.collection.files());
        let columns = column_sections(self, id)?;
        let writer =
            LexWriter::begin_columns(files.draft(&name)?, files.spools(&name, LEX_SPOOLS), columns, self.io.deadline)?;
        let mut writer = writer;
        let count = self.rows(&mut writer)?;
        self.lists(&mut writer)?;
        let mut ordered = writer.keyed()?;
        let tables: Vec<&Sorted<16>> = self.parts.iter().map(|part| part.opened.rows.keys()).collect();
        sorted::merge(self.io, &tables, &|part, row| self.kept.get(part)?.row(row), &mut ordered)?;
        let imprint = ordered.finish()?;
        files.promote(&name)?;
        Ok(Filed { count, imprint })
    }

    fn rows(&self, writer: &mut LexWriter<'_>) -> Result<u32, Failure> {
        let mut written = 0_u32;
        for source in self.sources() {
            written = written.saturating_add(copy_rows(self.io, writer, &source)?);
        }
        Ok(written)
    }

    fn lists(&self, writer: &mut LexWriter<'_>) -> Result<(), Failure> {
        let mut cursors: Vec<Terms<'_>> = self.parts.iter().map(|part| part.opened.words.terms()).collect();
        while let Some(least) = self.least(&mut cursors)? {
            writer.term(&least)?;
            for (cursor, source) in cursors.iter_mut().zip(self.sources()) {
                self.post(writer, cursor, &source, &least)?;
            }
        }
        Ok(())
    }

    fn least(&self, cursors: &mut [Terms<'_>]) -> Result<Option<String>, Failure> {
        let mut least: Option<String> = None;
        for cursor in cursors {
            if let Some(term) = cursor.peek(self.io)?
                && least.as_ref().is_none_or(|held| term.text < *held)
            {
                least = Some(term.text.clone());
            }
        }
        Ok(least)
    }

    fn post(
        &self,
        writer: &mut LexWriter<'_>,
        cursor: &mut Terms<'_>,
        source: &Donor<'_>,
        least: &str,
    ) -> Result<(), Failure> {
        let Some(term) = cursor.take(least) else { return Ok(()) };
        for posting in source.part.opened.words.listed(self.io, &term)?.postings() {
            if let Some(row) = source.kept.row(posting.row) {
                writer.posting(row, posting.impact)?;
            }
        }
        Ok(())
    }

    fn haul(&self) -> Haul<'_> {
        let lots = self.sources().map(|source| {
            let mut files: Vec<&Arc<Vectors>> = source.part.vectors.iter().collect();
            files.sort_by_key(|vectors| vectors.first());
            let kept = source.kept;
            Lot { files, alive: Box::new(move |row| kept.row(row).is_some()) }
        });
        let alive = self.kept.iter().map(|kept| kept.dead.rows().saturating_sub(kept.dead.count())).sum();
        Haul { collection: self.collection, io: self.io, lots: lots.collect(), alive }
    }
}

fn column_sections<'a>(merge: &Merge<'a>, id: u64) -> Result<ColumnSections<'a>, Failure> {
    let files = merge.collection.files();
    let name = lex_name(id);
    let [values, heads] = files.spools(&name, COLUMN_SPOOLS);
    let mut builder = ColumnsBuilder::begin(values, heads);
    for field in field_names(merge.parts) {
        builder.start(&field);
        for (part, kept) in merge.parts.iter().zip(&merge.kept) {
            append_source(merge.io, &mut builder, part, kept, &field)?;
        }
        builder.finish_field()?;
    }
    Ok(builder.finish())
}

fn field_names(parts: &[&Part]) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    for part in parts {
        names.extend(part.opened.rows.columns().names());
    }
    names
}

fn append_source(
    io: Io<'_>,
    builder: &mut ColumnsBuilder<'_>,
    part: &Part,
    kept: &Kept,
    field: &str,
) -> Result<(), Failure> {
    part.opened.rows.columns().for_each_row(io, field, &mut |ColumnRow { row, values }| {
        let Some(row) = kept.row(row) else { return Ok(()) };
        builder.push(ColumnRow { row, values })
    })
}

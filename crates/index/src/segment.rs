use std::collections::BTreeSet;
use std::ops::Range;

use sift_core::fields::{FieldValue, normalised};
use sift_core::hash::ContentHash;
use sift_core::num::{at, thin, wide};
use sift_core::text::Converted;
use sift_core::words::folded;
use sift_store::failure::Failure;
use sift_store::manifest::{Conversion, Segment, lex_name, text_name};

use crate::collection::Collection;
use crate::column_write::{ColumnSections, ColumnsBuilder};
use crate::columns::ColumnRow;
use crate::lex::{LexWriter, RULES, Row, write_lex};
use crate::packed_places::{PLACE_HEADS, WORD_PLACES};
use crate::rows::{Span, Touched};
use crate::text::TextWriter;
use crate::wording::Wording;

pub struct Cut {
    pub span: Span,
    pub touched: Touched,
    pub key: [u8; 16],
    pub terms: Wording,
    pub marked: bool,
}

pub(crate) const COLUMN_SPOOLS: [&str; 2] = ["column-values", "column-heads"];

pub struct Derived {
    pub hash: ContentHash,
    pub converted: Converted,
    pub fields: Vec<FieldValue>,
    pub cuts: Vec<Cut>,
    pub convert: Option<Conversion>,
}

impl Derived {
    #[must_use]
    pub fn held(&self) -> u64 {
        let text = &self.converted;
        let listed = [
            size_of::<Self>(),
            text.text().len(),
            at(text.lines()).saturating_mul(size_of::<u32>()),
            size_of_val(text.blocks()),
            size_of_val(self.cuts.as_slice()),
            size_of_val(self.fields.as_slice()),
        ];
        let fields = self.fields.iter().map(|field| field.name.len().saturating_add(field.value.len()));
        let words = self.cuts.iter().map(|cut| cut.terms.held());
        listed.into_iter().chain(fields).map(wide).chain(words).fold(0, u64::saturating_add)
    }
}

pub(crate) const TEXT_SPOOLS: [&str; 4] = ["contents", "frame-index", "marks", "fields"];
pub(crate) const LEX_SPOOLS: [&str; 5] = ["heads", "terms", "place-rows", WORD_PLACES, PLACE_HEADS];

pub fn built(collection: &Collection, id: u64, drafts: Vec<Derived>) -> Result<Segment, Failure> {
    let (deadline, files) = (collection.working().deadline, collection.files());
    let (text, lex) = (text_name(id), lex_name(id));
    let mut texts = TextWriter::begin(files.draft(&text)?, files.spools(&text, TEXT_SPOOLS), deadline)?;
    let (mut rows, mut contents) = (Vec::new(), Vec::with_capacity(drafts.len()));
    let mut hashes = Vec::with_capacity(drafts.len());
    let mut converts = BTreeSet::new();
    for draft in drafts {
        let content = texts.count();
        texts.add(&draft.hash, &draft.converted, &draft.fields)?;
        hashes.push((draft.hash, content));
        let fields = folded_fields(&draft.fields);
        let start = thin(rows.len());
        converts.extend(draft.convert);
        let placed = |cut: Cut| Row {
            span: Span { content, ..cut.span },
            touched: cut.touched,
            key: cut.key,
            terms: cut.terms,
            marked: cut.marked,
        };
        rows.extend(draft.cuts.into_iter().map(placed));
        contents.push(FieldedRows { fields, rows: start..thin(rows.len()) });
    }
    hashes.sort_unstable();
    let mut ordered = texts.indexed()?;
    for (hash, content) in &hashes {
        ordered.entry(hash.bytes(), *content)?;
    }
    let mut segment = Segment { id, rows: thin(rows.len()), rules: RULES, ..Segment::default() };
    segment.converts = converts.into_iter().collect();
    segment.text = ordered.finish()?;
    files.promote(&text)?;
    let columns = column_sections(collection, &lex, &contents)?;
    let writer = LexWriter::begin_columns(files.draft(&lex)?, files.spools(&lex, LEX_SPOOLS), columns, deadline)?;
    segment.lex = write_lex(writer, rows)?;
    files.promote(&lex)?;
    Ok(segment)
}

fn folded_fields(fields: &[FieldValue]) -> Vec<FieldValue> {
    fields.iter().map(|field| FieldValue { name: folded(field.name.trim()), value: normalised(&field.value) }).collect()
}

struct FieldedRows {
    fields: Vec<FieldValue>,
    rows: Range<u32>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct ColumnCell<'a> {
    name: &'a str,
    start: u32,
    value: &'a str,
    end: u32,
}

fn cells(contents: &[FieldedRows]) -> Vec<ColumnCell<'_>> {
    let mut found: Vec<ColumnCell<'_>> = Vec::new();
    for FieldedRows { fields, rows } in contents.iter().filter(|fielded| !fielded.rows.is_empty()) {
        let Range { start, end } = *rows;
        found.extend(fields.iter().map(|field| ColumnCell { name: &field.name, start, value: &field.value, end }));
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn fill(builder: &mut ColumnsBuilder<'_>, held: &[ColumnCell<'_>]) -> Result<(), Failure> {
    let [ColumnCell { start, end, .. }, ..] = held else { return Ok(()) };
    let values: Vec<String> = held.iter().map(|cell| cell.value.to_owned()).collect();
    (*start..*end).try_for_each(|row| builder.push(ColumnRow { row, values: values.clone() }))
}

fn column_sections<'a>(
    collection: &'a Collection,
    lex: &str,
    contents: &[FieldedRows],
) -> Result<ColumnSections<'a>, Failure> {
    let files = collection.files();
    let [values, heads] = files.spools(lex, COLUMN_SPOOLS);
    let mut builder = ColumnsBuilder::begin(values, heads);
    for column in cells(contents).chunk_by(|one, next| one.name == next.name) {
        let [ColumnCell { name, .. }, ..] = column else { continue };
        builder.start(name);
        column.chunk_by(|one, next| one.start == next.start).try_for_each(|held| fill(&mut builder, held))?;
        builder.finish_field()?;
    }
    Ok(builder.finish())
}

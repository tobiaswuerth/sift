use std::collections::{BTreeSet, HashMap, HashSet};

use sift_core::fields::{FieldValue, term};
use sift_core::hash::ContentHash;
use sift_core::num::{at, thin, wide};
use sift_core::text::Converted;
use sift_core::words::folded;
use sift_store::failure::Failure;
use sift_store::manifest::{Conversion, Segment, lex_name, text_name};

use crate::collection::Collection;
use crate::column_write::{ColumnSections, ColumnsBuilder};
use crate::lex::{LexWriter, RULES, Row, write_lex};
use crate::rows::{Span, Touched};
use crate::text::TextWriter;
use crate::wording::{Weighted, Wording};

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
pub(crate) const LEX_SPOOLS: [&str; 3] = ["heads", "terms", "place-rows"];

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
        contents.push(draft.fields);
        converts.extend(draft.convert);
        let placed = |cut: Cut| Row {
            span: Span { content, ..cut.span },
            touched: cut.touched,
            key: cut.key,
            terms: cut.terms,
            marked: cut.marked,
        };
        rows.extend(draft.cuts.into_iter().map(placed));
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
    let columns = column_sections(collection, &lex, &mut rows, &contents)?;
    let writer = LexWriter::begin_columns(files.draft(&lex)?, files.spools(&lex, LEX_SPOOLS), columns, deadline)?;
    segment.lex = write_lex(writer, rows)?;
    files.promote(&lex)?;
    Ok(segment)
}

fn folded_fields(fields: &[FieldValue]) -> Vec<FieldValue> {
    fields
        .iter()
        .map(|field| FieldValue { name: folded(field.name.trim()), value: folded(field.value.trim()) })
        .collect()
}

fn field_names(contents: &[Vec<FieldValue>]) -> Vec<String> {
    let mut names = BTreeSet::new();
    for field in contents.iter().flatten() {
        names.insert(field.name.clone());
    }
    names.into_iter().collect()
}

fn values_for(fields: &[FieldValue], name: &str) -> Vec<String> {
    let mut values: Vec<String> =
        fields.iter().filter(|field| field.name == name).map(|field| field.value.clone()).collect();
    values.sort_unstable();
    values.dedup();
    values
}

#[derive(Default)]
struct Sharing {
    last: HashMap<String, u32>,
    shared: HashSet<String>,
}

impl Sharing {
    fn see(&mut self, content: u32, values: &[String]) {
        for value in values {
            if self.shared.contains(value) {
                continue;
            }
            match self.last.get(value) {
                Some(seen) if *seen != content => {
                    self.last.remove(value);
                    self.shared.insert(value.clone());
                }
                Some(_) => {}
                None => {
                    self.last.insert(value.clone(), content);
                }
            }
        }
    }
}

fn add_shared_terms(
    rows: &[Row],
    added: &mut [Vec<Weighted>],
    contents: &[Vec<FieldValue>],
    name: &str,
    shared: &HashSet<String>,
) {
    for (row, more) in rows.iter().zip(added) {
        let Some(contents) = contents.get(at(row.span.content)) else { continue };
        let values = values_for(contents, name).into_iter().filter(|value| shared.contains(value));
        more.extend(values.map(|value| Weighted { text: term(name, &value), impact: 0 }));
    }
}

fn column_sections<'a>(
    collection: &'a Collection,
    lex: &str,
    rows: &mut [Row],
    contents: &[Vec<FieldValue>],
) -> Result<ColumnSections<'a>, Failure> {
    let files = collection.files();
    let [values, heads] = files.spools(lex, COLUMN_SPOOLS);
    let mut builder = ColumnsBuilder::begin(values, heads);
    let folded: Vec<Vec<FieldValue>> = contents.iter().map(|fields| folded_fields(fields)).collect();
    let mut added: Vec<Vec<Weighted>> = rows.iter().map(|_| Vec::new()).collect();
    for name in field_names(&folded) {
        builder.start(&name);
        let mut sharing = Sharing::default();
        for row in rows.iter() {
            let held = folded.get(at(row.span.content)).map_or_else(Vec::new, |fields| values_for(fields, &name));
            sharing.see(row.span.content, &held);
            builder.push(&held)?;
        }
        builder.finish_field()?;
        add_shared_terms(rows, &mut added, &folded, &name, &sharing.shared);
    }
    let sections = builder.finish();
    for (row, more) in rows.iter_mut().zip(added) {
        row.terms = row.terms.with(more);
    }
    Ok(sections)
}

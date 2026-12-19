use sift_core::fields::FieldValue;
use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::text::Converted;
use sift_store::failure::Failure;
use sift_store::manifest::{Segment, lex_name, text_name};

use crate::collection::Collection;
use crate::lex::{LexWriter, RULES, Row, Weighted, write_lex};
use crate::rows::Place;
use crate::text::TextWriter;

pub struct Cut {
    pub place: Place,
    pub key: [u8; 16],
    pub terms: Vec<Weighted>,
}

pub struct Derived {
    pub hash: ContentHash,
    pub converted: Converted,
    pub fields: Vec<FieldValue>,
    pub cuts: Vec<Cut>,
}

pub(crate) const TEXT_SPOOLS: [&str; 4] = ["contents", "frame-index", "marks", "fields"];
pub(crate) const LEX_SPOOLS: [&str; 2] = ["heads", "terms"];

pub fn built(collection: &Collection, id: u64, drafts: Vec<Derived>) -> Result<Segment, Failure> {
    let (deadline, files) = (collection.patient().deadline, collection.files());
    let (text, lex) = (text_name(id), lex_name(id));
    let mut texts = TextWriter::begin(files.draft(&text)?, files.spools(&text, TEXT_SPOOLS), deadline)?;
    let mut rows = Vec::new();
    let mut hashes = Vec::with_capacity(drafts.len());
    for draft in drafts {
        let content = texts.count();
        texts.add(&draft.hash, &draft.converted, &draft.fields)?;
        hashes.push((draft.hash, content));
        let placed = |cut: Cut| Row { place: Place { content, ..cut.place }, key: cut.key, terms: cut.terms };
        rows.extend(draft.cuts.into_iter().map(placed));
    }
    hashes.sort_unstable();
    let mut ordered = texts.indexed()?;
    for (hash, content) in &hashes {
        ordered.entry(hash.bytes(), *content)?;
    }
    let mut segment = Segment { id, rows: thin(rows.len()), rules: RULES, ..Segment::default() };
    segment.text = ordered.finish()?;
    files.promote(&text)?;
    segment.lex = write_lex(LexWriter::begin(files.draft(&lex)?, files.spools(&lex, LEX_SPOOLS), deadline)?, rows)?;
    files.promote(&lex)?;
    Ok(segment)
}

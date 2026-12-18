use sift_core::hash::ContentHash;
use sift_core::num::thin;
use sift_core::text::Converted;

use crate::lex::{Row, lexed};
use crate::lexicon::Place;
use crate::texts::TextWriter;

/// A passage of a draft: where it lies (its content is the draft's) and its terms.
pub struct Cut {
    pub place: Place,
    pub terms: Vec<(String, u8)>,
}

pub struct Draft {
    pub hash: ContentHash,
    pub converted: Converted,
    pub cuts: Vec<Cut>,
}

pub struct Built {
    pub text: Vec<u8>,
    pub lex: Vec<u8>,
    pub rows: u32,
}

#[must_use]
pub fn built(drafts: Vec<Draft>) -> Built {
    let mut texts = TextWriter::default();
    let mut rows = Vec::new();
    for (content, draft) in drafts.into_iter().enumerate() {
        texts.add(&draft.hash, &draft.converted);
        for cut in draft.cuts {
            rows.push(Row { place: Place { content: thin(content), ..cut.place }, terms: cut.terms });
        }
    }
    let count = thin(rows.len());
    Built { text: texts.finish(), lex: lexed(rows), rows: count }
}

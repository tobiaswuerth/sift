use std::collections::BTreeMap;

use sift_core::num::{at, far, thin};
use sift_core::text::{Block, Converted};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::lex::written;
use crate::lexicon::List;
use crate::scan::covered;
use crate::snapshot::Part;
use crate::texts::TextWriter;
use crate::vectors::{Vectors, coded};

pub struct Merged {
    pub text: Vec<u8>,
    pub lex: Vec<u8>,
    pub rows: u32,
    pub vectors: Option<Vec<u8>>,
}

#[derive(Default)]
struct Codes {
    width: u32,
    signs: Vec<u8>,
    values: Vec<u8>,
}

/// One segment holding the live contents of the given ones, in their order; dead rows are left out, and vectors are
/// carried over when every row of every part has them.
pub fn merged(io: Io<'_>, parts: &[&Part]) -> Result<Merged, Failure> {
    let encoded = parts.iter().all(|part| covered(&part.vectors) == part.opened.lexicon.rows());
    let width = parts.iter().find_map(|part| part.vectors.first()).map(|vectors| vectors.width);
    let mut codes = encoded.then_some(width).flatten().map(|width| Codes { width, ..Codes::default() });
    let mut texts = TextWriter::default();
    let mut places: Vec<(u32, u32, u32)> = Vec::new();
    let mut lists: BTreeMap<String, Vec<(u32, u8)>> = BTreeMap::new();
    let mut contents = 0_u32;
    for part in parts {
        let lexicon = &part.opened.lexicon;
        let mut renumbered: Vec<Option<u32>> = vec![None; at(lexicon.rows())];
        let stored = match codes.as_ref() {
            Some(_) => Some(stored(io, &part.vectors)?),
            None => None,
        };
        for content in 0..part.opened.texts.count() {
            let rows = lexicon.rows_of(content);
            if rows.clone().all(|row| part.dead.contains(row)) {
                continue;
            }
            copied(io, part, content, &mut texts)?;
            for row in rows {
                let place = lexicon.place(row).unwrap_or_default();
                if let Some(slot) = renumbered.get_mut(at(row)) {
                    *slot = Some(thin(places.len()));
                }
                places.push((contents, place.first_line, place.last_line));
                if let (Some(codes), Some(stored)) = (codes.as_mut(), stored.as_ref()) {
                    carried(codes, stored, row);
                }
            }
            contents += 1;
        }
        for term in lexicon.terms() {
            let list = lexicon.list(io, term)?;
            let kept = list
                .iter()
                .flat_map(List::pairs)
                .filter_map(|(row, impact)| renumbered.get(at(row)).copied().flatten().map(|row| (row, impact)));
            let kept: Vec<(u32, u8)> = kept.collect();
            if !kept.is_empty() {
                lists.entry(term.to_owned()).or_default().extend(kept);
            }
        }
    }
    let rows = thin(places.len());
    let vectors = codes.map(|codes| coded(0, (rows, codes.width), &codes.signs, &codes.values));
    Ok(Merged { text: texts.finish(), lex: written(&places, lists.into_iter().collect()), rows, vectors })
}

fn copied(io: Io<'_>, part: &Part, content: u32, texts: &mut TextWriter) -> Result<(), Failure> {
    let opened = &part.opened.texts;
    let lines = opened.lines(io, content, 1, opened.length(content))?;
    let blocks: Vec<Block> = opened.marks(content).iter().map(|mark| mark.block).collect();
    let hash = opened.hash(content).unwrap_or_default();
    texts.add(&hash, &Converted::laid(&lines.join("\n")).blocked(blocks));
    Ok(())
}

type Stored = Vec<(u32, u32, Vec<u8>, Vec<u8>)>;

fn stored(io: Io<'_>, vectors: &[std::sync::Arc<Vectors>]) -> Result<Stored, Failure> {
    let mut stored = Vec::new();
    for part in vectors {
        let (signs, codes) = part.whole(io)?;
        stored.push((part.first, part.width, signs, codes));
    }
    Ok(stored)
}

fn carried(codes: &mut Codes, stored: &Stored, row: u32) {
    let held = stored.iter().find(|(first, _, signs, _)| {
        let stride = far(u64::from(codes.width).div_ceil(8));
        row >= *first && at(row - first) < signs.len() / stride.max(1)
    });
    if let Some((first, width, signs, held)) = held {
        let (stride, width) = (at(*width).div_ceil(8), at(*width));
        let offset = at(row - first);
        codes.signs.extend(signs.get(offset * stride..(offset + 1) * stride).unwrap_or_default());
        codes.values.extend(held.get(offset * width..(offset + 1) * width).unwrap_or_default());
    }
}

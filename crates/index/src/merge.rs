use sift_core::num::{at, far, thin};
use sift_core::text::{Block, Converted};
use sift_store::failure::Failure;
use sift_store::files::Io;

use crate::lex::LexWriter;
use crate::lexicon::List;
use crate::lexicon::Place;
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
/// carried over when every row of every part has them. Word lists are merged one term at a time.
pub fn merged(io: Io<'_>, parts: &[&Part]) -> Result<Merged, Failure> {
    let encoded = parts.iter().all(|part| covered(&part.vectors) == part.opened.lexicon.rows());
    let width = parts.iter().find_map(|part| part.vectors.first()).map(|vectors| vectors.width);
    let mut codes = encoded.then_some(width).flatten().map(|width| Codes { width, ..Codes::default() });
    let mut texts = TextWriter::default();
    let mut places: Vec<Place> = Vec::new();
    let mut renumbered: Vec<Vec<u32>> = Vec::new();
    let mut contents = 0_u32;
    for part in parts {
        let lexicon = &part.opened.lexicon;
        let mut map = vec![GONE; at(lexicon.rows())];
        let stored = match codes.as_ref() {
            Some(_) => Some(stored(io, &part.vectors)?),
            None => None,
        };
        for content in 0..part.opened.texts.count() {
            let rows = lexicon.rows_of(content);
            // A content without passages stays: it is cheap, and a document may still name it.
            if !rows.is_empty() && rows.clone().all(|row| part.dead.contains(row)) {
                continue;
            }
            copied(io, part, content, &mut texts)?;
            for row in rows {
                let place = lexicon.place(row).unwrap_or_default();
                map.get_mut(at(row)).into_iter().for_each(|slot| *slot = thin(places.len()));
                places.push(Place { content: contents, ..place });
                if let (Some(codes), Some(stored)) = (codes.as_mut(), stored.as_ref()) {
                    carried(codes, stored, row);
                }
            }
            contents += 1;
        }
        renumbered.push(map);
    }
    let rows = thin(places.len());
    let lex = words(io, parts, &renumbered, LexWriter::new(&places))?;
    let vectors = codes.map(|codes| coded(0, (rows, codes.width), &codes.signs, &codes.values));
    Ok(Merged { text: texts.finish(), lex, rows, vectors })
}

const GONE: u32 = u32::MAX;

fn words(io: Io<'_>, parts: &[&Part], renumbered: &[Vec<u32>], mut writer: LexWriter) -> Result<Vec<u8>, Failure> {
    let mut cursors: Vec<_> = parts.iter().map(|part| part.opened.lexicon.terms().peekable()).collect();
    let mut list = Vec::new();
    while let Some(least) = cursors.iter_mut().filter_map(|cursor| cursor.peek().copied()).min() {
        list.clear();
        for ((cursor, part), map) in cursors.iter_mut().zip(parts).zip(renumbered) {
            if cursor.next_if_eq(&least).is_none() {
                continue;
            }
            let held = part.opened.lexicon.list(io, least)?;
            let kept = held.iter().flat_map(List::pairs).filter_map(|(row, impact)| {
                map.get(at(row)).copied().filter(|row| *row != GONE).map(|row| (row, impact))
            });
            list.extend(kept);
        }
        if !list.is_empty() {
            writer.term(least, &list);
        }
    }
    Ok(writer.finish())
}

fn copied(io: Io<'_>, part: &Part, content: u32, texts: &mut TextWriter) -> Result<(), Failure> {
    let opened = &part.opened.texts;
    let lines = opened.lines(io, content, 1, opened.length(content))?;
    let blocks: Vec<Block> = opened.marks(content).iter().map(|mark| mark.block).collect();
    let hash = opened.hash(content).unwrap_or_default();
    // Every line ends in a newline, so that a last empty line stays a line.
    let text: String = lines.iter().flat_map(|line| [line.as_str(), "\n"]).collect();
    texts.add(&hash, &Converted::laid(&text).blocked(blocks));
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
    let stride = far(u64::from(codes.width).div_ceil(8));
    let holding =
        stored.iter().filter(|(first, _, signs, _)| row >= *first && at(row - first) < signs.len() / stride.max(1));
    for (first, width, signs, held) in holding.take(1) {
        let (stride, width) = (at(*width).div_ceil(8), at(*width));
        let offset = at(row - first);
        codes.signs.extend(signs.get(offset * stride..(offset + 1) * stride).unwrap_or_default());
        codes.values.extend(held.get(offset * width..(offset + 1) * width).unwrap_or_default());
    }
}

use std::ops::Range;

use crate::num::{at, thin};
use crate::place::Place;
use crate::text::{Block, Converted, Kind};
use crate::words;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policy {
    target: u32,
    most: u32,
}

impl Policy {
    pub const STANDARD: Self = Self { target: 200, most: 400 };

    #[must_use]
    pub fn new(target: u32, most: u32) -> Option<Self> {
        (target > 0 && most >= target).then_some(Self { target, most })
    }

    #[must_use]
    pub const fn target(self) -> u32 {
        self.target
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Passage {
    pub start: u32,
    pub end: u32,
    pub first_line: u32,
    pub last_line: u32,
    pub first_place: Option<Place>,
    pub last_place: Option<Place>,
    pub marked: bool,
}

struct Atom {
    start: usize,
    words: u32,
    opens: bool,
}

pub struct Reaching {
    reach: Vec<u32>,
}

impl Reaching {
    #[must_use]
    pub fn of(blocks: &[Block]) -> Self {
        let reached = blocks.iter().scan(0_u32, |most, block| {
            *most = (*most).max(block.last_line);
            Some(*most)
        });
        Self { reach: reached.collect() }
    }

    #[must_use]
    pub fn crossing<'a>(&self, blocks: &'a [Block], first_line: u32, last_line: u32) -> &'a [Block] {
        let from = self.reach.partition_point(|reached| *reached < first_line);
        let until = blocks.partition_point(|block| block.first_line <= last_line);
        blocks.get(from..until).unwrap_or_default()
    }
}

#[must_use]
pub fn cut(converted: &Converted, policy: Policy) -> Vec<Passage> {
    let mut starts: Vec<usize> = Vec::new();
    let mut held = 0_u32;
    let mut bare = false;
    for atom in atoms(converted, policy) {
        let over = held > 0 && held.saturating_add(atom.words) > policy.target;
        let past = held.saturating_add(atom.words) > policy.most;
        let split = if bare { past } else { atom.opens || over };
        if starts.is_empty() || split {
            starts.push(if starts.is_empty() { 0 } else { atom.start });
            held = 0;
            bare = atom.opens;
        } else {
            bare = bare && atom.opens;
        }
        held = held.saturating_add(atom.words);
    }
    let starts = bounded(converted.text(), &starts);
    let ends = starts.iter().skip(1).copied().chain([converted.text().len()]);
    let reaching = Reaching::of(converted.blocks());
    starts.iter().zip(ends).map(|(start, end)| passage(converted, &reaching, *start..end)).collect()
}

const MOST_BYTES: usize = 4 << 10;

fn bounded(text: &str, starts: &[usize]) -> Vec<usize> {
    let mut bounded = Vec::with_capacity(starts.len());
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    for (start, end) in starts.iter().copied().zip(ends) {
        let mut at = start;
        bounded.push(at);
        while end.saturating_sub(at) > MOST_BYTES {
            let reach = text.floor_char_boundary(at.saturating_add(MOST_BYTES));
            at = text.get(at..reach).map_or(reach, |piece| at.saturating_add(first_part(piece)));
            bounded.push(at);
        }
    }
    bounded
}

fn first_part(piece: &str) -> usize {
    let line = piece.rfind('\n').map(|place| place.saturating_add(1));
    let sentence = || words::sentences(piece).last().map(|sentence| sentence.offset).filter(|start| *start > 0);
    let word = || words::starts(piece).last().copied().filter(|start| *start > 0);
    line.or_else(sentence).or_else(word).unwrap_or(piece.len())
}

fn passage(converted: &Converted, reaching: &Reaching, bytes: Range<usize>) -> Passage {
    let Range { start, end } = bytes;
    let (first_line, last_line) = (converted.line_at(start), converted.line_at(end.saturating_sub(1)));
    let run = reaching.crossing(converted.blocks(), first_line, last_line);
    let crossing = || run.iter().filter(move |block| block.last_line >= first_line);
    let touching = || crossing().filter(|block| block.place.is_some());
    let first_place = touching().next().and_then(|block| block.place.clone());
    let last_place = touching().next_back().and_then(|block| block.place.clone());
    let marked = crossing().any(|block| block.marked);
    Passage { start: thin(start), end: thin(end), first_line, last_line, first_place, last_place, marked }
}

fn atoms(converted: &Converted, policy: Policy) -> Vec<Atom> {
    let mut atoms = Vec::new();
    for block in converted.blocks() {
        let start = converted.start(block.first_line);
        let end = converted.start(block.last_line.saturating_add(1));
        let text = converted.text().get(start..end).unwrap_or_default();
        let heading = matches!(block.kind, Kind::Heading(_));
        let split = split(text, start, policy).into_iter().zip(0_u32..);
        atoms.extend(split.map(|(atom, number)| Atom { opens: heading && number == 0, ..atom }));
    }
    atoms
}

fn split(text: &str, base: usize, policy: Policy) -> Vec<Atom> {
    let words = words::count(text);
    if words <= policy.most {
        return vec![Atom { start: base, words, opens: false }];
    }
    let mut atoms = Vec::new();
    for words::Sentence { offset, text: sentence } in words::sentences(text) {
        let counted = words::count(sentence);
        if counted <= policy.most {
            atoms.push(Atom { start: base.saturating_add(offset), words: counted, opens: false });
            continue;
        }
        for (run, chunk) in words::starts(sentence).chunks(at(policy.target)).enumerate() {
            let first = if run == 0 { 0 } else { chunk.first().copied().unwrap_or(0) };
            atoms.push(Atom {
                start: base.saturating_add(offset).saturating_add(first),
                words: thin(chunk.len()),
                opens: false,
            });
        }
    }
    atoms
}

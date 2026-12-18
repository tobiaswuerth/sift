use crate::num::{at, thin};
use crate::text::{Converted, Kind};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Passage {
    pub start: u32,
    pub end: u32,
    pub first_line: u32,
    pub last_line: u32,
}

struct Atom {
    start: usize,
    words: u32,
    opens: bool,
}

/// The passages of a converted content. A heading opens a passage, and so does a block that would take the passage
/// past the target; headings alone are no passage, so the block after them joins them whatever its length.
#[must_use]
pub fn cut(converted: &Converted, policy: Policy) -> Vec<Passage> {
    let mut starts: Vec<usize> = Vec::new();
    let mut held = 0_u32;
    let mut bare = false;
    for atom in atoms(converted, policy) {
        let over = held > 0 && held + atom.words > policy.target;
        if starts.is_empty() || (!bare && (atom.opens || over)) {
            starts.push(if starts.is_empty() { 0 } else { atom.start });
            held = 0;
            bare = atom.opens;
        } else {
            bare = bare && atom.opens;
        }
        held += atom.words;
    }
    let starts = bounded(converted.text(), &starts);
    let ends = starts.iter().skip(1).copied().chain([converted.text().len()]);
    starts.iter().zip(ends).map(|(start, end)| passage(converted, *start, end)).collect()
}

/// The most bytes a passage holds: text with few words (rules, tables of symbols, data) is cut by its length, at a
/// line's end where one falls within reach.
const MOST_BYTES: usize = 4 << 10;

fn bounded(text: &str, starts: &[usize]) -> Vec<usize> {
    let mut bounded = Vec::with_capacity(starts.len());
    let ends = starts.iter().skip(1).copied().chain([text.len()]);
    for (start, end) in starts.iter().copied().zip(ends) {
        let mut at = start;
        bounded.push(at);
        while end.saturating_sub(at) > MOST_BYTES {
            let reach = text.floor_char_boundary(at + MOST_BYTES);
            let line = text.get(at..reach).and_then(|piece| piece.rfind('\n')).map(|place| at + place + 1);
            at = line.filter(|line| *line < reach).unwrap_or(reach);
            bounded.push(at);
        }
    }
    bounded
}

fn passage(converted: &Converted, start: usize, end: usize) -> Passage {
    Passage {
        start: thin(start),
        end: thin(end),
        first_line: converted.line_at(start),
        last_line: converted.line_at(end.saturating_sub(1)),
    }
}

fn atoms(converted: &Converted, policy: Policy) -> Vec<Atom> {
    let mut atoms = Vec::new();
    for block in converted.blocks() {
        let start = converted.start(block.first_line);
        let end = converted.start(block.last_line.saturating_add(1));
        let text = converted.text().get(start..end).unwrap_or_default();
        let from = atoms.len();
        split(text, start, policy, &mut atoms);
        let opens = matches!(block.kind, Kind::Heading(_));
        atoms.get_mut(from).into_iter().for_each(|first| first.opens = opens);
    }
    atoms
}

fn split(text: &str, base: usize, policy: Policy, atoms: &mut Vec<Atom>) {
    let words = words::count(text);
    if words <= policy.most {
        atoms.push(Atom { start: base, words, opens: false });
        return;
    }
    for (offset, sentence) in words::sentences(text) {
        let counted = words::count(sentence);
        if counted <= policy.most {
            atoms.push(Atom { start: base + offset, words: counted, opens: false });
            continue;
        }
        for (run, chunk) in words::starts(sentence).chunks(at(policy.target)).enumerate() {
            let first = if run == 0 { 0 } else { chunk.first().copied().unwrap_or(0) };
            atoms.push(Atom { start: base + offset + first, words: thin(chunk.len()), opens: false });
        }
    }
}

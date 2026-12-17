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

#[must_use]
pub fn cut(converted: &Converted, policy: Policy) -> Vec<Passage> {
    let mut starts: Vec<usize> = Vec::new();
    let mut held = 0_u32;
    for atom in atoms(converted, policy) {
        if starts.is_empty() || atom.opens || (held > 0 && held + atom.words > policy.target) {
            starts.push(if starts.is_empty() { 0 } else { atom.start });
            held = 0;
        }
        held += atom.words;
    }
    let ends = starts.iter().skip(1).copied().chain([converted.text().len()]);
    starts.iter().zip(ends).map(|(start, end)| passage(converted, *start, end)).collect()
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

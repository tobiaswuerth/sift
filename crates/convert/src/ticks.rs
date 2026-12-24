use crate::painting::Patch;
use crate::paragraphs::{LetterTrail, LinePlace, PrintedLetter};
use crate::symbols::{TICKED, UNTICKED};

const BELOW: f32 = 0.25;
const SAME_LINE: f32 = 0.1;

pub(crate) struct TickBox {
    pub(crate) place: Patch,
    pub(crate) ticked: bool,
}

struct PlacedSign {
    at: usize,
    sign: char,
    begins: bool,
    ends: bool,
    place: LinePlace,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MarkSide {
    Before,
    Instead,
    Behind,
}

struct PlacedMark<'s> {
    label: &'s PlacedSign,
    side: MarkSide,
    left: f32,
    sign: char,
}

impl PlacedSign {
    const fn end(&self) -> usize {
        self.at.saturating_add(self.sign.len_utf8())
    }

    fn is_drawn_alone(&self) -> bool {
        self.begins && self.ends && !self.sign.is_alphanumeric()
    }
}

impl TickBox {
    fn beside<'s>(&self, signs: &'s [PlacedSign]) -> impl Iterator<Item = &'s PlacedSign> {
        let height = self.place.top - self.place.bottom;
        let (lowest, usual) = (height.mul_add(-BELOW, self.place.bottom), height.mul_add(BELOW, self.place.bottom));
        let span = lowest..=self.place.top;
        let off = move |sign: &PlacedSign| (sign.place.baseline - usual).abs();
        let near = signs.iter().filter(move |sign| span.contains(&sign.place.baseline));
        let least = near.clone().map(off).min_by(f32::total_cmp).unwrap_or_default();
        near.filter(move |sign| off(sign) <= height.mul_add(SAME_LINE, least))
    }

    fn placed<'s>(&self, signs: &'s [PlacedSign]) -> Option<PlacedMark<'s>> {
        let middle = f32::midpoint(self.place.left, self.place.right);
        let along = |one: &&PlacedSign, other: &&PlacedSign| one.place.left.total_cmp(&other.place.left);
        let span = self.place.left..self.place.right;
        let printed = self.beside(signs).find(|sign| sign.is_drawn_alone() && span.contains(&sign.place.left));
        let next = self.beside(signs).filter(|sign| sign.place.left >= middle).min_by(along);
        let last = self.beside(signs).filter(|sign| sign.place.left < middle).max_by(along);
        let behind = last.map_or(f32::INFINITY, |sign| self.place.left - sign.place.left);
        let next = next.filter(|sign| sign.place.left - self.place.right <= behind);
        let instead = printed.map(|sign| (sign, MarkSide::Instead));
        let before = next.map(|sign| (sign, MarkSide::Before));
        let (label, side) = instead.or(before).or_else(|| last.map(|sign| (sign, MarkSide::Behind)))?;
        let fits = match side {
            MarkSide::Before => label.begins,
            MarkSide::Instead => true,
            MarkSide::Behind => label.ends,
        };
        let sign = if self.ticked { TICKED } else { UNTICKED };
        fits.then_some(PlacedMark { label, side, left: self.place.left, sign })
    }
}

impl PlacedMark<'_> {
    const fn at(&self) -> usize {
        match self.side {
            MarkSide::Before | MarkSide::Instead => self.label.at,
            MarkSide::Behind => self.label.end(),
        }
    }
}

pub(crate) fn ticked(text: String, letters: &[PrintedLetter], boxes: &[TickBox]) -> String {
    let signs = if boxes.is_empty() { Vec::new() } else { placed_signs(&text, letters) };
    let mut marks: Vec<PlacedMark<'_>> = boxes.iter().filter_map(|tick| tick.placed(&signs)).collect();
    if marks.is_empty() {
        return text;
    }
    marks.sort_by(|one, other| one.at().cmp(&other.at()).then_with(|| one.left.total_cmp(&other.left)));
    let (mut written, mut from) = (String::with_capacity(text.len()), 0);
    for mark in marks {
        written.push_str(text.get(from..mark.at()).unwrap_or_default());
        from = from.max(mark.at());
        match mark.side {
            MarkSide::Before => written.extend([mark.sign, ' ']),
            MarkSide::Behind => written.extend([' ', mark.sign]),
            MarkSide::Instead => {
                written.push(mark.sign);
                from = from.max(mark.label.end());
            }
        }
    }
    written.push_str(text.get(from..).unwrap_or_default());
    written
}

fn placed_signs(text: &str, letters: &[PrintedLetter]) -> Vec<PlacedSign> {
    let (mut trail, mut before) = (LetterTrail::of(letters), ' ');
    let mut signs = Vec::new();
    let mut rest = text.char_indices().peekable();
    while let Some((at, sign)) = rest.next() {
        let begins = std::mem::replace(&mut before, sign).is_whitespace();
        if sign.is_whitespace() {
            continue;
        }
        let ends = rest.peek().is_none_or(|(_, next)| next.is_whitespace());
        signs.extend(trail.find(sign).map(|place| PlacedSign { at, sign, begins, ends, place }));
    }
    signs
}

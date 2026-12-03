use std::borrow::Cow;
use std::mem;

use crate::ascending::found_in;

use crate::postings::{STEPS, TOP};

const ROUNDING: f64 = 1e-9;
const WORD: usize = 64;
const UNTOLD: &str = "a query is told with parts that are not each under one other, or with leaves it does not hold";

pub type Mask = Vec<bool>;
pub type Present = Vec<usize>;
pub type Holding<'a> = Cow<'a, [usize]>;
pub type Counting<'a> = Vec<(usize, Holding<'a>)>;

pub enum Node {
    Leaf(usize),
    Not([usize; 2]),
    Or(Vec<usize>),
    And(Vec<usize>),
}

pub struct Expression {
    nodes: Vec<Node>,
}

pub fn may_reach(bound: f64, threshold: f64) -> bool {
    bound * (1.0 + ROUNDING) >= threshold
}

pub fn unreached_alone(ascending: &[f64], threshold: f64) -> usize {
    let mut total = 0.0;
    for (at, &most) in ascending.iter().enumerate() {
        total += most;
        if may_reach(total, threshold) {
            return at;
        }
    }
    ascending.len()
}

pub fn unquantized(step: u8) -> f64 {
    f64::from(step) * (TOP / STEPS)
}

fn marked(parts: &[Holding]) -> Vec<u64> {
    let all = || parts.iter().flat_map(|part| part.iter().copied());
    let mut words = vec![0u64; all().max().map_or(0, |most| most / WORD + 1)];
    for each in all() {
        words[each / WORD] |= 1 << (each % WORD);
    }
    words
}

fn either(parts: &[Holding]) -> Holding<'static> {
    let words = marked(parts);
    let size: u64 = words.iter().map(|word| u64::from(word.count_ones())).sum();
    let mut held = Vec::with_capacity(usize::try_from(size).unwrap_or(0));
    for (at, &word) in words.iter().enumerate() {
        let mut left = word;
        while left != 0 {
            held.push(at * WORD + usize::try_from(left.trailing_zeros()).unwrap_or(0));
            left &= left - 1;
        }
    }
    Cow::Owned(held)
}

fn joined(parts: Vec<Cow<[bool]>>, both: fn(bool, bool) -> bool) -> Mask {
    let mut parts = parts.into_iter();
    let first = parts.next().unwrap_or_default().into_owned();
    parts.fold(first, |mut held, part| {
        held.truncate(part.len());
        for (one, &other) in held.iter_mut().zip(part.iter()) {
            *one = both(*one, other);
        }
        held
    })
}

fn common(one: &[usize], other: &[usize]) -> Present {
    let (fewer, more) = if one.len() <= other.len() {
        (one, other)
    } else {
        (other, one)
    };
    let mut found = found_in(more);
    fewer.iter().copied().filter(|each| found(each).is_some()).collect()
}

fn apart(kept: &[usize], dropped: &[usize]) -> Present {
    let mut found = found_in(dropped);
    kept.iter().copied().filter(|each| found(each).is_none()).collect()
}

fn every(parts: Vec<Holding>) -> Holding {
    let mut parts = parts.into_iter();
    let first = parts.next().unwrap_or_default();
    parts.fold(first, |held, part| Cow::Owned(common(&held, &part)))
}

fn narrowed<'a>(counting: Counting<'a>, held: &[usize]) -> Counting<'a> {
    let each = |(leaf, present): (usize, Holding)| (leaf, Cow::Owned(common(&present, held)));
    counting.into_iter().map(each).collect()
}

impl Node {
    fn parts(&self) -> &[usize] {
        match self {
            Self::Leaf(_) => &[],
            Self::Not(both) => both,
            Self::Or(parts) | Self::And(parts) => parts,
        }
    }

    fn sound(&self, at: usize, leaves: usize) -> bool {
        let parts = self.parts();
        let inside = parts.iter().all(|&part| part < at);
        match self {
            Self::Leaf(leaf) => *leaf < leaves,
            Self::Not(_) => inside,
            Self::Or(_) | Self::And(_) => inside && !parts.is_empty(),
        }
    }

    fn of_leaves(&self, nodes: &[Self]) -> bool {
        let leaf = |&part: &usize| nodes.get(part).is_some_and(|node| matches!(node, Self::Leaf(_)));
        self.parts().iter().all(leaf)
    }
}

impl Expression {
    pub fn new(nodes: Vec<Node>, leaves: usize) -> Result<Self, String> {
        let mut under = vec![0usize; nodes.len()];
        for (at, node) in nodes.iter().enumerate() {
            if !node.sound(at, leaves) {
                return Err(UNTOLD.to_owned());
            }
            for &part in node.parts() {
                under[part] += 1;
            }
        }
        let Some((root, rest)) = under.split_last() else {
            return Err(UNTOLD.to_owned());
        };
        if *root != 0 || rest.iter().any(|&times| times != 1) {
            return Err(UNTOLD.to_owned());
        }
        Ok(Self { nodes })
    }

    fn root(&self) -> Option<&Node> {
        self.nodes.last()
    }

    pub fn flat(&self) -> bool {
        self.root()
            .is_some_and(|root| matches!(root, Node::Or(_)) && root.of_leaves(&self.nodes))
    }

    pub fn conjunction(&self) -> bool {
        self.root()
            .is_some_and(|root| matches!(root, Node::And(_)) && root.of_leaves(&self.nodes))
    }

    pub fn may_hold<'a>(&self, present: &'a [Mask]) -> Cow<'a, [bool]> {
        let mut found: Vec<Cow<'a, [bool]>> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let mut taken = |parts: &[usize]| -> Vec<Cow<'a, [bool]>> {
                parts.iter().map(|&part| mem::take(&mut found[part])).collect()
            };
            let held = match node {
                Node::Leaf(leaf) => Cow::Borrowed(present.get(*leaf).map_or(&[][..], Vec::as_slice)),
                Node::Not([kept, _]) => mem::take(&mut found[*kept]),
                Node::Or(parts) => Cow::Owned(joined(taken(parts), |one, other| one || other)),
                Node::And(parts) => Cow::Owned(joined(taken(parts), |one, other| one && other)),
            };
            found.push(held);
        }
        found.pop().unwrap_or_default()
    }

    pub fn counted<'a>(&self, present: &'a [Present]) -> (Holding<'a>, Counting<'a>) {
        let mut found: Vec<(Holding<'a>, Counting<'a>)> = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            let held = match node {
                Node::Leaf(leaf) => {
                    let here: Holding<'a> = Cow::Borrowed(present.get(*leaf).map_or(&[][..], Vec::as_slice));
                    (here.clone(), vec![(*leaf, here)])
                }
                Node::Not([kept, dropped]) => {
                    let ((here, counting), (gone, _)) = (mem::take(&mut found[*kept]), mem::take(&mut found[*dropped]));
                    let held = apart(&here, &gone);
                    let counting = narrowed(counting, &held);
                    (Cow::Owned(held), counting)
                }
                Node::Or(parts) | Node::And(parts) => {
                    let parts: Vec<(Holding<'a>, Counting<'a>)> =
                        parts.iter().map(|&part| mem::take(&mut found[part])).collect();
                    let (each, countings): (Vec<Holding<'a>>, Vec<Counting<'a>>) = parts.into_iter().unzip();
                    let counting: Counting<'a> = countings.into_iter().flatten().collect();
                    if matches!(node, Node::Or(_)) {
                        (either(&each), counting)
                    } else {
                        let held = every(each);
                        let counting = narrowed(counting, &held);
                        (held, counting)
                    }
                }
            };
            found.push(held);
        }
        found.pop().unwrap_or_default()
    }
}

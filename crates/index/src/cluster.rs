use sift_core::num::thin;

use crate::blanks::blank;
use crate::residue::{Residue, residue};
use crate::vectors::code;

pub const LEAF_ROWS: usize = 64;
const FAN_OUT: usize = 64;
const SAMPLE_A_CENTRE: usize = 256;
const TRAINING_ROUNDS: usize = 8;
const BLOCK_VALUES: usize = 32;

#[derive(Clone, Copy)]
pub struct Coded<'a> {
    pub row: u32,
    pub code: &'a [u8],
}

struct Homed<'a> {
    owner: usize,
    member: Coded<'a>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Clusters {
    pub centres: Vec<u8>,
    pub sizes: Vec<u32>,
    pub members: Vec<u8>,
    pub signs: Vec<u8>,
}

#[derive(Clone, Copy)]
pub struct Widths {
    pub width: usize,
    pub short: usize,
}

fn product(one: &[u8], other: &[u8]) -> i32 {
    one.iter().zip(other).fold(0_i32, |sum, (left, right)| {
        let short = i16::from(left.cast_signed()).wrapping_mul(i16::from(right.cast_signed()));
        sum.wrapping_add(i32::from(short))
    })
}

#[must_use]
pub fn dot(one: &[u8], other: &[u8]) -> i32 {
    let shared = one.len().min(other.len());
    let (blocks, last) = one.get(..shared).unwrap_or(one).as_chunks::<BLOCK_VALUES>();
    let (others, rest) = other.get(..shared).unwrap_or(other).as_chunks::<BLOCK_VALUES>();
    let whole = blocks.iter().zip(others).fold(0_i32, |sum, (left, right)| sum.wrapping_add(product(left, right)));
    whole.wrapping_add(product(last, rest))
}

#[must_use]
pub fn nearest(code: &[u8], centres: &[u8], width: usize) -> usize {
    let scored = centres.chunks_exact(width.max(1)).map(|centre| dot(code, centre));
    scored.enumerate().max_by_key(|scored| scored.1).map_or(0, |scored| scored.0)
}

fn mean(members: &[Coded<'_>], width: usize) -> Vec<u8> {
    let mut sums = vec![0.0_f32; width];
    for member in members {
        for (sum, value) in sums.iter_mut().zip(member.code) {
            *sum += f32::from(value.cast_signed());
        }
    }
    let middle: Vec<u8> = code(&sums).into_iter().map(i8::cast_unsigned).collect();
    match members.first() {
        Some(member) if blank(&middle) => member.code.to_vec(),
        _ => middle,
    }
}

fn parted<'a>(members: &[Coded<'a>], centres: &[u8], width: usize) -> Vec<Vec<Coded<'a>>> {
    let owners = members.iter().map(|member| Homed { owner: nearest(member.code, centres, width), member: *member });
    let mut homed: Vec<Homed<'a>> = owners.collect();
    homed.sort_by_key(|one| one.owner);
    let groups = homed.chunk_by(|one, next| one.owner == next.owner);
    groups.map(|group| group.iter().map(|one| one.member).collect()).collect()
}

fn trained(sample: &[Coded<'_>], count: usize, width: usize) -> Vec<u8> {
    let step = sample.len().div_ceil(count.max(1)).max(1);
    let mut centres: Vec<u8> = sample.iter().step_by(step).flat_map(|member| member.code.iter().copied()).collect();
    for _ in 0..TRAINING_ROUNDS {
        centres = parted(sample, &centres, width).iter().flat_map(|part| mean(part, width)).collect();
    }
    centres
}

fn split<'a>(members: &[Coded<'a>], width: usize, most: usize) -> Vec<Vec<Coded<'a>>> {
    let count = members.len().div_ceil(most.max(1)).clamp(2, FAN_OUT);
    let stride = members.len().div_ceil(count.saturating_mul(SAMPLE_A_CENTRE)).max(1);
    let sample: Vec<Coded<'a>> = members.iter().step_by(stride).copied().collect();
    let parts = parted(members, &trained(&sample, count, width), width);
    if parts.len() > 1 { parts } else { members.chunks(most.max(1)).map(<[Coded<'a>]>::to_vec).collect() }
}

fn file(clusters: &mut Clusters, members: &[Coded<'_>], widths: Widths) {
    let centre = mean(members, widths.width);
    for member in members {
        let Residue { signs, scale, own } = residue(member.code, &centre, widths.short);
        clusters.members.extend_from_slice(&member.row.to_le_bytes());
        clusters.members.extend_from_slice(&scale.to_le_bytes());
        clusters.members.extend_from_slice(&own.to_le_bytes());
        clusters.signs.extend(signs);
    }
    clusters.centres.extend(centre);
    clusters.sizes.push(thin(members.len()));
}

#[must_use]
pub fn rowed(codes: &[u8], width: usize) -> Vec<Coded<'_>> {
    (0_u32..).zip(codes.chunks_exact(width.max(1))).map(|(row, code)| Coded { row, code }).collect()
}

#[must_use]
pub fn grouped(all: Vec<Coded<'_>>, widths: Widths) -> Clusters {
    let mut clusters = Clusters::default();
    let mut waiting = vec![all];
    while let Some(members) = waiting.pop().filter(|members| !members.is_empty()) {
        if members.len() > LEAF_ROWS {
            waiting.extend(split(&members, widths.width, LEAF_ROWS).into_iter().rev());
        } else {
            file(&mut clusters, &members, widths);
        }
    }
    clusters
}

enum Fork {
    Cell(u32),
    Split { centres: Vec<u8>, children: Vec<Self> },
}

pub struct Coarse {
    root: Fork,
    cells: u32,
    width: usize,
}

fn forked(members: &[Coded<'_>], coarse: &mut Coarse, most: usize) -> Fork {
    if members.len() <= most {
        coarse.cells = coarse.cells.saturating_add(1);
        return Fork::Cell(coarse.cells.saturating_sub(1));
    }
    let parts = split(members, coarse.width, most);
    let centres = parts.iter().flat_map(|part| mean(part, coarse.width)).collect();
    Fork::Split { centres, children: parts.iter().map(|part| forked(part, coarse, most)).collect() }
}

fn celled(fork: &Fork, code: &[u8], width: usize) -> u32 {
    match fork {
        Fork::Cell(cell) => *cell,
        Fork::Split { centres, children } => {
            let scored = centres.chunks_exact(width.max(1)).zip(children);
            scored.max_by_key(|scored| dot(code, scored.0)).map_or(0, |scored| celled(scored.1, code, width))
        }
    }
}

impl Coarse {
    #[must_use]
    pub fn grown(sample: &[Coded<'_>], width: usize, most: usize) -> Self {
        let mut coarse = Self { root: Fork::Cell(0), cells: 0, width };
        coarse.root = forked(sample, &mut coarse, most.max(1));
        coarse
    }

    #[must_use]
    pub const fn cells(&self) -> u32 {
        self.cells
    }

    #[must_use]
    pub fn cell(&self, code: &[u8]) -> u32 {
        celled(&self.root, code, self.width)
    }
}

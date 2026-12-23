use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

use sift_core::num::{at, rounded, wide};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_store::container::{Container, Packed, Tagged, packed};
use sift_store::failure::Failure;
use sift_store::files::Io;

const SPREAD: f32 = 4.0;

#[must_use]
pub fn bits(vector: &[f32]) -> Vec<u8> {
    let packed = vector.chunks(8).map(|eight| {
        let set = eight.iter().enumerate().filter(|(_, value)| **value > 0.0);
        set.fold(0_u8, |byte, (place, _)| byte | (1 << place))
    });
    packed.collect()
}

#[must_use]
pub fn code(vector: &[f32]) -> Vec<i8> {
    let size = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    let wide = f32::from(u16::try_from(vector.len()).unwrap_or(u16::MAX)).sqrt() * 127.0;
    let scale = if size > 0.0 { wide / (SPREAD * size) } else { 0.0 };
    vector.iter().map(|value| rounded((value * scale).clamp(-127.0, 127.0))).collect()
}

pub(crate) fn blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|byte| *byte == 0)
}

#[must_use]
pub fn shortened(vector: &[f32], width: u32) -> Vec<f32> {
    let kept = vector.get(..at(width)).unwrap_or(vector);
    let size = kept.iter().map(|value| value * value).sum::<f32>().sqrt().max(f32::MIN_POSITIVE);
    kept.iter().map(|value| value / size).collect()
}

#[must_use]
pub fn alike(query: &[f32], code: &[i8]) -> f32 {
    let dot: f32 = query.iter().zip(code).map(|(one, other)| one * f32::from(*other)).sum();
    let size: f32 = code.iter().map(|value| f32::from(*value) * f32::from(*value)).sum();
    dot / size.sqrt().max(f32::MIN_POSITIVE)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Extent {
    pub first: u32,
    pub rows: u32,
    pub width: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Clustering {
    pub clusters: u32,
    pub short: u32,
}

pub const MEMBER_BYTES: usize = 12;

#[derive(Default)]
pub struct Centred {
    pub centres: Vec<u8>,
    pub starts: Vec<u32>,
}

#[must_use]
pub fn coded(span: Extent, signs: &[u8], codes: &[u8]) -> Packed {
    packed(&[
        Tagged { tag: "head", bytes: &head(span, Clustering::default()) },
        Tagged { tag: "bits", bytes: signs },
        Tagged { tag: "codes", bytes: codes },
    ])
}

#[must_use]
pub fn head(span: Extent, clustering: Clustering) -> Vec<u8> {
    let mut head = Writer::default();
    for number in [span.first, span.rows, span.width, clustering.clusters, clustering.short] {
        head.number(u64::from(number));
    }
    head.finish()
}

#[must_use]
pub fn stride(width: u32) -> usize {
    at(width).div_ceil(8)
}

fn signs(code: &[u8]) -> u8 {
    let set = code.iter().enumerate().filter(|(_, value)| value.cast_signed() > 0);
    set.fold(0_u8, |byte, (place, _)| byte | (1 << place))
}

pub struct Vectors {
    pub(crate) container: Container,
    pub(crate) centred: Mutex<Option<Arc<Centred>>>,
    id: u64,
    first: u32,
    rows: u32,
    width: u32,
    end: u32,
    clustering: Clustering,
}

struct Preface {
    span: Extent,
    clustering: Clustering,
}

fn sized(container: &Container, tag: &str, count: u32, each: u64) -> bool {
    u64::from(count).checked_mul(each) == Some(container.length(tag))
}

fn whole(container: &Container, preface: &Preface) -> bool {
    let Preface { span, clustering } = preface;
    let codes = sized(container, "codes", span.rows, u64::from(span.width));
    if clustering.clusters == 0 {
        return codes && clustering.short == 0 && sized(container, "bits", span.rows, wide(stride(span.width)));
    }
    let starts = clustering.clusters.checked_add(1).is_some_and(|ends| sized(container, "starts", ends, 4));
    codes
        && starts
        && span.first == 0
        && clustering.short <= span.width
        && sized(container, "centres", clustering.clusters, u64::from(span.width))
        && sized(container, "members", span.rows, wide(MEMBER_BYTES))
        && sized(container, "signs", span.rows, wide(stride(clustering.short)))
}

impl Vectors {
    #[must_use]
    pub const fn id(&self) -> u64 {
        self.id
    }

    #[must_use]
    pub const fn first(&self) -> u32 {
        self.first
    }

    #[must_use]
    pub const fn rows(&self) -> u32 {
        self.rows
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    pub fn open(io: Io<'_>, path: &Path, id: u64) -> Result<Self, Failure> {
        let container = Container::open(io, path)?;
        let head = container.whole(io, "head")?;
        let preface = headed(&head).map_err(|Damaged| container.damaged())?;
        let Preface { span: Extent { first, rows, width }, clustering } = preface;
        let end = first.checked_add(rows).filter(|_| whole(&container, &preface)).ok_or_else(|| container.damaged())?;
        Ok(Self { container, centred: Mutex::default(), id, first, rows, width, end, clustering })
    }

    pub(crate) const fn end(&self) -> u32 {
        self.end
    }

    #[must_use]
    pub const fn clustering(&self) -> Clustering {
        self.clustering
    }

    pub fn bits(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        if self.clustering.clusters > 0 {
            let codes = self.codes(io, rows)?;
            return Ok(codes.chunks(at(self.width)).flat_map(|row| row.chunks(8).map(signs)).collect());
        }
        let stride = wide(stride(self.width));
        let start = u64::from(rows.start).saturating_mul(stride);
        let end = u64::from(rows.end).saturating_mul(stride);
        self.container.read(io, "bits", start..end)
    }

    pub fn codes(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        let width = u64::from(self.width);
        let start = u64::from(rows.start).saturating_mul(width);
        let end = u64::from(rows.end).saturating_mul(width);
        self.container.read(io, "codes", start..end)
    }

    pub fn codes_of(&self, io: Io<'_>, rows: &[u32]) -> Result<Vec<u8>, Failure> {
        let width = u64::from(self.width);
        let starts = rows.iter().map(|row| u64::from(*row).saturating_mul(width));
        let ranges: Vec<Range<u64>> = starts.map(|start| start..start.saturating_add(width)).collect();
        self.container.gathered(io, "codes", &ranges)
    }
}

fn headed(head: &[u8]) -> Result<Preface, Damaged> {
    let mut reader = Reader::new(head);
    let span = Extent { first: reader.small()?, rows: reader.small()?, width: reader.small()? };
    let clustering = Clustering { clusters: reader.small()?, short: reader.small()? };
    if reader.is_empty() && span.width > 0 { Ok(Preface { span, clustering }) } else { Err(Damaged) }
}

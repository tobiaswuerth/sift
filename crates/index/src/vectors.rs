use std::ops::Range;
use std::path::Path;

use sift_core::num::{at, rounded, wide};
use sift_core::wire::{Damaged, Reader, Writer};
use sift_store::container::{Container, packed};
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

#[must_use]
pub fn coded(span: Extent, signs: &[u8], codes: &[u8]) -> Vec<u8> {
    packed(&[("head", &head(span)), ("bits", signs), ("codes", codes)])
}

#[must_use]
pub fn head(span: Extent) -> Vec<u8> {
    let mut head = Writer::default();
    for number in [span.first, span.rows, span.width] {
        head.number(u64::from(number));
    }
    head.finish()
}

pub struct Vectors {
    container: Container,
    pub id: u64,
    pub first: u32,
    pub rows: u32,
    pub width: u32,
}

impl Vectors {
    pub fn open(io: Io<'_>, path: &Path, id: u64) -> Result<Self, Failure> {
        let container = Container::open(io, path)?;
        let head = container.whole(io, "head")?;
        let (first, rows, width) = headed(&head).map_err(|_| container.damaged())?;
        let whole = container.length("bits") == u64::from(rows) * wide(at(width).div_ceil(8))
            && container.length("codes") == u64::from(rows) * u64::from(width);
        if whole { Ok(Self { container, id, first, rows, width }) } else { Err(container.damaged()) }
    }

    #[must_use]
    pub fn stride(&self) -> usize {
        at(self.width).div_ceil(8)
    }

    pub fn bits(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        let stride = wide(self.stride());
        self.container.read(io, "bits", u64::from(rows.start) * stride..u64::from(rows.end) * stride)
    }

    pub fn codes(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        let width = u64::from(self.width);
        self.container.read(io, "codes", u64::from(rows.start) * width..u64::from(rows.end) * width)
    }

    pub fn code(&self, io: Io<'_>, row: u32) -> Result<Vec<i8>, Failure> {
        let width = u64::from(self.width);
        let bytes = self.container.read(io, "codes", u64::from(row) * width..(u64::from(row) + 1) * width)?;
        Ok(bytes.into_iter().map(u8::cast_signed).collect())
    }
}

fn headed(head: &[u8]) -> Result<(u32, u32, u32), Damaged> {
    let mut reader = Reader::new(head);
    let found = (reader.small()?, reader.small()?, reader.small()?);
    if reader.is_empty() && found.2 > 0 { Ok(found) } else { Err(Damaged) }
}

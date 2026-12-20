use std::ops::Range;
use std::path::Path;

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
pub fn coded(span: Extent, signs: &[u8], codes: &[u8]) -> Packed {
    packed(&[
        Tagged { tag: "head", bytes: &head(span) },
        Tagged { tag: "bits", bytes: signs },
        Tagged { tag: "codes", bytes: codes },
    ])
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
    pub(crate) container: Container,
    id: u64,
    first: u32,
    rows: u32,
    width: u32,
    end: u32,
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
        let Extent { first, rows, width } = headed(&head).map_err(|Damaged| container.damaged())?;
        let end = first.checked_add(rows).ok_or_else(|| container.damaged())?;
        let stride = wide(at(width).div_ceil(8));
        let bits = u64::from(rows).checked_mul(stride);
        let codes = u64::from(rows).checked_mul(u64::from(width));
        let whole = bits == Some(container.length("bits")) && codes == Some(container.length("codes"));
        if whole { Ok(Self { container, id, first, rows, width, end }) } else { Err(container.damaged()) }
    }

    pub(crate) const fn end(&self) -> u32 {
        self.end
    }

    #[must_use]
    pub fn stride(&self) -> usize {
        at(self.width).div_ceil(8)
    }

    pub fn bits(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        let stride = wide(self.stride());
        let start = u64::from(rows.start).checked_mul(stride).ok_or_else(|| self.container.damaged())?;
        let end = u64::from(rows.end).checked_mul(stride).ok_or_else(|| self.container.damaged())?;
        self.container.read(io, "bits", start..end)
    }

    pub fn codes(&self, io: Io<'_>, rows: Range<u32>) -> Result<Vec<u8>, Failure> {
        let width = u64::from(self.width);
        let start = u64::from(rows.start).checked_mul(width).ok_or_else(|| self.container.damaged())?;
        let end = u64::from(rows.end).checked_mul(width).ok_or_else(|| self.container.damaged())?;
        self.container.read(io, "codes", start..end)
    }

    pub fn code(&self, io: Io<'_>, row: u32) -> Result<Vec<i8>, Failure> {
        let width = u64::from(self.width);
        let next = row.checked_add(1).ok_or_else(|| self.container.damaged())?;
        let start = u64::from(row).checked_mul(width).ok_or_else(|| self.container.damaged())?;
        let end = u64::from(next).checked_mul(width).ok_or_else(|| self.container.damaged())?;
        let bytes = self.container.read(io, "codes", start..end)?;
        Ok(bytes.into_iter().map(u8::cast_signed).collect())
    }
}

fn headed(head: &[u8]) -> Result<Extent, Damaged> {
    let mut reader = Reader::new(head);
    let found = Extent { first: reader.small()?, rows: reader.small()?, width: reader.small()? };
    if reader.is_empty() && found.width > 0 { Ok(found) } else { Err(Damaged) }
}

use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::read_listed;

pub const MOST_PAGES: u32 = 20_000;
pub const MOST_PIXELS: u32 = 1 << 22;
pub const PIXEL_BYTES: u32 = 3;

const CAUSE_WORDLESS: u8 = 0;
const CAUSE_UNSEEN: u8 = 1;
const CAUSE_GARBLED: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadingCause {
    Wordless,
    Unseen,
    Garbled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageToRead {
    pub number: u32,
    pub cause: ReadingCause,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagesWanted {
    pub within: String,
    pub pages: Vec<u32>,
    pub longest: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawnPage {
    pub number: u32,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl ReadingCause {
    const fn tag(self) -> u8 {
        match self {
            Self::Wordless => CAUSE_WORDLESS,
            Self::Unseen => CAUSE_UNSEEN,
            Self::Garbled => CAUSE_GARBLED,
        }
    }

    const fn of(tag: u8) -> Result<Self, Damaged> {
        match tag {
            CAUSE_WORDLESS => Ok(Self::Wordless),
            CAUSE_UNSEEN => Ok(Self::Unseen),
            CAUSE_GARBLED => Ok(Self::Garbled),
            _ => Err(Damaged),
        }
    }
}

#[must_use]
pub fn rising(mut numbers: impl Iterator<Item = u32>) -> bool {
    let mut above = 0;
    numbers.all(|number| {
        let risen = number > above;
        above = number;
        risen
    })
}

pub fn write_to_read(writer: &mut Writer, pages: &[PageToRead]) {
    writer.number(wide(pages.len()));
    for page in pages {
        writer.number(u64::from(page.number));
        writer.byte(page.cause.tag());
    }
}

pub fn read_to_read(reader: &mut Reader<'_>) -> Result<Vec<PageToRead>, Damaged> {
    let pages = read_listed(reader, u64::from(MOST_PAGES), |reader| {
        Ok(PageToRead { number: reader.small()?, cause: ReadingCause::of(reader.byte()?)? })
    })?;
    if rising(pages.iter().map(|page| page.number)) { Ok(pages) } else { Err(Damaged) }
}

pub fn write_request(writer: &mut Writer, wanted: &PagesWanted) {
    writer.text(&wanted.within);
    writer.number(wide(wanted.pages.len()));
    for number in &wanted.pages {
        writer.number(u64::from(*number));
    }
    writer.number(u64::from(wanted.longest));
}

pub fn read_request(reader: &mut Reader<'_>) -> Result<PagesWanted, Damaged> {
    let within = reader.text()?.to_owned();
    let pages = read_listed(reader, u64::from(MOST_PAGES), Reader::small)?;
    let longest = u16::try_from(reader.small()?)?;
    if rising(pages.iter().copied()) { Ok(PagesWanted { within, pages, longest }) } else { Err(Damaged) }
}

pub fn write_page(writer: &mut Writer, page: &DrawnPage) {
    writer.number(u64::from(page.number));
    writer.number(u64::from(page.width));
    writer.number(u64::from(page.height));
    writer.bytes(&page.pixels);
}

pub fn read_page(reader: &mut Reader<'_>) -> Result<DrawnPage, Damaged> {
    let (number, width, height) = (reader.small()?, reader.small()?, reader.small()?);
    let size = width.checked_mul(height).filter(|size| (1..=MOST_PIXELS).contains(size)).ok_or(Damaged)?;
    let pixels = reader.bytes()?;
    if wide(pixels.len()) != u64::from(size).saturating_mul(u64::from(PIXEL_BYTES)) {
        return Err(Damaged);
    }
    Ok(DrawnPage { number, width, height, pixels: pixels.to_vec() })
}

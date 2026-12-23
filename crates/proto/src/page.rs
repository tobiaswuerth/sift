use sift_core::num::wide;
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::read_listed;

pub const MOST_PAGES: u32 = 20_000;
pub const MOST_PIXELS: u32 = 1 << 22;
pub const PIXEL_BYTES: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ReadingCause {
    Wordless,
    Unseen,
    Garbled,
    Pictured,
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl Picture {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, Damaged> {
        let size = width.checked_mul(height).filter(|size| (1..=MOST_PIXELS).contains(size)).ok_or(Damaged)?;
        let whole = wide(pixels.len()) == u64::from(size).saturating_mul(u64::from(PIXEL_BYTES));
        if whole { Ok(Self { width, height, pixels }) } else { Err(Damaged) }
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

const CAUSE_WORDLESS: u8 = 0;
const CAUSE_UNSEEN: u8 = 1;
const CAUSE_GARBLED: u8 = 2;
const CAUSE_PICTURED: u8 = 3;

impl ReadingCause {
    const fn tag(self) -> u8 {
        match self {
            Self::Wordless => CAUSE_WORDLESS,
            Self::Unseen => CAUSE_UNSEEN,
            Self::Garbled => CAUSE_GARBLED,
            Self::Pictured => CAUSE_PICTURED,
        }
    }

    const fn of(tag: u8) -> Result<Self, Damaged> {
        match tag {
            CAUSE_WORDLESS => Ok(Self::Wordless),
            CAUSE_UNSEEN => Ok(Self::Unseen),
            CAUSE_GARBLED => Ok(Self::Garbled),
            CAUSE_PICTURED => Ok(Self::Pictured),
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

pub(crate) fn write_picture(writer: &mut Writer, picture: &Picture) {
    write_sides(writer, picture.width, picture.height);
    writer.bytes(&picture.pixels);
}

pub(crate) fn read_picture(reader: &mut Reader<'_>) -> Result<Picture, Damaged> {
    let (width, height) = (reader.small()?, reader.small()?);
    Picture::new(width, height, reader.bytes()?.to_vec())
}

pub fn write_page(writer: &mut Writer, page: &DrawnPage) {
    writer.number(u64::from(page.number));
    write_sides(writer, page.width, page.height);
    writer.bytes(&page.pixels);
}

fn write_sides(writer: &mut Writer, width: u32, height: u32) {
    writer.number(u64::from(width));
    writer.number(u64::from(height));
}

pub fn read_page(reader: &mut Reader<'_>) -> Result<DrawnPage, Damaged> {
    let number = reader.small()?;
    let Picture { width, height, pixels } = read_picture(reader)?;
    Ok(DrawnPage { number, width, height, pixels })
}

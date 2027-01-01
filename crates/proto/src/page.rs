use sift_core::num::{at, whole, wide};
use sift_core::page::{PageArea, PageToRead, PageView, ReadingCause};
use sift_core::wire::{Damaged, Reader, Writer};

use crate::block::read_listed;

pub const MOST_PAGES: u32 = 20_000;
pub const MOST_FIGURES_A_FILE: u32 = 2_000;
pub(crate) const MOST_VIEWS: u64 = 22_000;
pub const MOST_PIXELS: u32 = 1 << 22;
pub const PIXEL_BYTES: u32 = 3;
pub const LEAST_CROP_SIDE: u32 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PagesWanted {
    pub within: String,
    pub pages: Vec<PageView>,
    pub longest: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrawnPage {
    pub number: u32,
    pub part: u32,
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

    #[must_use]
    pub fn bytes(&self) -> u64 {
        wide(self.pixels.len())
    }

    #[must_use]
    pub fn cropped(&self, corners: &[f32]) -> Option<Self> {
        let [left, right] = edge(corners, 0, self.width);
        let [top, bottom] = edge(corners, 1, self.height);
        let (width, height) = (right.checked_sub(left)?, bottom.checked_sub(top)?);
        if width < LEAST_CROP_SIDE || height < LEAST_CROP_SIDE {
            return None;
        }
        let colours = at(PIXEL_BYTES);
        let stride = at(self.width).saturating_mul(colours);
        let span = at(left).saturating_mul(colours)..at(right).saturating_mul(colours);
        let rows = self.pixels.chunks(stride.max(1)).skip(at(top)).take(at(height));
        let pixels = rows.flat_map(|row| row.get(span.clone()).unwrap_or(&[])).copied().collect();
        Some(Self { width, height, pixels })
    }
}

fn edge(corners: &[f32], first: usize, most: u32) -> [u32; 2] {
    let along = corners.iter().skip(first).step_by(2).copied();
    let low = along.clone().fold(f32::MAX, f32::min).max(0.0).floor();
    let high = along.fold(f32::MIN, f32::max).max(0.0).ceil();
    let within = |value: f32| u32::try_from(whole(f64::from(value))).unwrap_or(u32::MAX).min(most);
    [within(low), within(high)]
}

#[must_use]
pub fn rising(views: impl Iterator<Item = PageView>) -> bool {
    let mut before = PageView::whole(0);
    let mut views = views;
    views.all(|view| {
        let risen = (view.page, view.part) > (before.page, before.part) && view.page > 0;
        before = view;
        risen
    })
}

fn write_view(writer: &mut Writer, view: &PageView) {
    writer.number(u64::from(view.page));
    writer.number(u64::from(view.part));
    if view.part > 0 {
        writer.raw(&[view.area.left(), view.area.bottom(), view.area.right(), view.area.top()]);
    }
}

fn read_view(reader: &mut Reader<'_>) -> Result<PageView, Damaged> {
    let (page, part) = (reader.small()?, reader.small()?);
    if part == 0 {
        return Ok(PageView::whole(page));
    }
    let (left, bottom, right, top) = (reader.byte()?, reader.byte()?, reader.byte()?, reader.byte()?);
    Ok(PageView { page, part, area: PageArea::new(left, bottom, right, top).ok_or(Damaged)? })
}

pub fn write_to_read(writer: &mut Writer, pages: &[PageToRead]) {
    writer.number(wide(pages.len()));
    for page in pages {
        write_view(writer, &page.view);
        writer.byte(page.cause.tag());
        writer.number(u64::from(page.above));
    }
}

pub fn read_to_read(reader: &mut Reader<'_>) -> Result<Vec<PageToRead>, Damaged> {
    let pages = read_listed(reader, MOST_VIEWS, |reader| {
        let (view, cause) = (read_view(reader)?, ReadingCause::of(reader.byte()?)?);
        Ok(PageToRead { view, cause, above: reader.small()? })
    })?;
    let whole = |page: &PageToRead| page.view.part == 0;
    let named = pages.iter().all(|page| whole(page) == (page.cause != ReadingCause::Figure));
    if named && rising(pages.iter().map(|page| page.view)) { Ok(pages) } else { Err(Damaged) }
}

pub fn write_request(writer: &mut Writer, wanted: &PagesWanted) {
    writer.text(&wanted.within);
    writer.number(wide(wanted.pages.len()));
    for view in &wanted.pages {
        write_view(writer, view);
    }
    writer.number(u64::from(wanted.longest));
}

pub fn read_request(reader: &mut Reader<'_>) -> Result<PagesWanted, Damaged> {
    let within = reader.text()?.to_owned();
    let pages = read_listed(reader, MOST_VIEWS, read_view)?;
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
    writer.number(u64::from(page.part));
    write_sides(writer, page.width, page.height);
    writer.bytes(&page.pixels);
}

fn write_sides(writer: &mut Writer, width: u32, height: u32) {
    writer.number(u64::from(width));
    writer.number(u64::from(height));
}

pub fn read_page(reader: &mut Reader<'_>) -> Result<DrawnPage, Damaged> {
    let (number, part) = (reader.small()?, reader.small()?);
    let Picture { width, height, pixels } = read_picture(reader)?;
    Ok(DrawnPage { number, part, width, height, pixels })
}

use std::iter::successors;

use sift_core::page::{PageToRead, ReadingCause};
use sift_proto::converting::{Message, Sent};
use sift_proto::page::DrawnPage;
use sift_proto::readout::{Body, Readout};

use crate::office::{Tested, read_sent};
use crate::pdf_kit::{drawn_of, wanted};
use crate::zipped::sourced;

pub(crate) const RED: [u8; 3] = [255, 0, 0];
pub(crate) const GREEN: [u8; 3] = [0, 255, 0];
pub(crate) const BLUE: [u8; 3] = [0, 0, 255];
pub(crate) const BLACK: [u8; 3] = [0, 0, 0];
pub(crate) const WHITE: [u8; 3] = [255, 255, 255];
pub(crate) const TOO_MUCH_PACKED: &str = "holds more packed data than is unpacked at once: save it anew";
pub(crate) const TOO_LARGE: &str = "holds more pixels than are read at once: save it smaller";
pub(crate) const CUT: &str = "ends before its last pixel";
const LOSS: u8 = 24;

#[derive(Clone)]
pub(crate) struct TiffTag {
    pub(crate) tag: u16,
    pub(crate) values: Vec<u32>,
}

struct StoredTag {
    kind: u16,
    bytes: Vec<u8>,
}

pub(crate) struct TiffPage {
    pub(crate) tags: Vec<TiffTag>,
    pub(crate) strip: Vec<u8>,
}

pub(crate) struct Bitmap {
    pub(crate) width: i32,
    pub(crate) height: i32,
    pub(crate) bits: u16,
    pub(crate) packing: u32,
    pub(crate) after: Vec<u8>,
    pub(crate) colours: u32,
    pub(crate) rows: Vec<u8>,
}

pub(crate) fn unhexed(hex: &str) -> Tested<Vec<u8>> {
    let digits: Vec<char> = hex.chars().filter(|digit| !digit.is_whitespace()).collect();
    digits.chunks(2).map(|pair| Ok(u8::from_str_radix(&pair.iter().collect::<String>(), 16)?)).collect()
}

pub(crate) fn without_text(name: &str, pages: u32) -> Readout {
    Readout {
        name: name.to_owned(),
        fields: crate::pdf_kit::fields(None, None, pages, pages),
        body: Body::Blocks(Vec::new()),
        to_read: (1..=pages).map(|number| PageToRead::whole(number, ReadingCause::Wordless)).collect(),
        source: None,
    }
}

pub(crate) fn inner_picture(name: &str, bytes: &[u8]) -> Readout {
    sourced(without_text(name, 1), bytes)
}

pub(crate) fn seen(name: &str, bytes: Vec<u8>) -> Tested<Vec<Readout>> {
    read_sent(name, Sent::Bytes(bytes))
}

pub(crate) fn answers(name: &str, bytes: Vec<u8>, pages: &[u32], longest: u16) -> Tested<Vec<Message>> {
    drawn_of(name, Sent::Bytes(bytes), wanted("", pages, longest))
}

pub(crate) fn picture(name: &str, bytes: Vec<u8>, longest: u16) -> Tested<DrawnPage> {
    match answers(name, bytes, &[1], longest)?.as_slice() {
        [Message::Drawn { id: 7, page }] => Ok(page.clone()),
        other => Err(format!("{name}: one drawn page and no more: {other:?}").into()),
    }
}

pub(crate) fn unseen(name: &str, bytes: Vec<u8>) -> Tested<String> {
    match answers(name, bytes, &[1], 100)?.as_slice() {
        [Message::Undrawn { id: 7, number: 1, part: 0, reason }] => Ok(reason.clone()),
        other => Err(format!("{name}: one page that is not drawn: {other:?}").into()),
    }
}

pub(crate) fn pixel(page: &DrawnPage, across: u32, down: u32) -> Tested<[u8; 3]> {
    let place = usize::try_from(down.saturating_mul(page.width).saturating_add(across))?;
    Ok(*page.pixels.as_chunks::<3>().0.get(place).ok_or("a pixel")?)
}

pub(crate) fn corners(page: &DrawnPage) -> Tested<Vec<[u8; 3]>> {
    let (right, bottom) = (page.width.saturating_sub(2), page.height.saturating_sub(2));
    [(1, 1), (right, 1), (1, bottom), (right, bottom)]
        .iter()
        .map(|(across, down)| pixel(page, *across, *down))
        .collect()
}

pub(crate) fn alike(seen: &[[u8; 3]], wanted: &[[u8; 3]]) -> bool {
    let mut pairs = seen.as_flattened().iter().zip(wanted.as_flattened());
    seen.len() == wanted.len() && pairs.all(|(one, other)| one.abs_diff(*other) <= LOSS)
}

pub(crate) fn tag(tag: u16, values: &[u32]) -> TiffTag {
    TiffTag { tag, values: values.to_vec() }
}

pub(crate) fn gray_page(width: u32, height: u32, more: Vec<TiffTag>) -> Tested<TiffPage> {
    let size = usize::try_from(width.saturating_mul(height))?;
    let shades = successors(Some(0_u8), |shade| Some(shade.wrapping_add(1)));
    let own = [(256, width), (257, height), (258, 8), (259, 1), (262, 1), (277, 1), (278, height)];
    let own = own.iter().filter(|(number, _)| more.iter().all(|given| given.tag != *number));
    let mut tags: Vec<TiffTag> = own.map(|(number, value)| tag(*number, &[*value])).collect();
    tags.extend(more);
    Ok(TiffPage { tags, strip: shades.take(size).collect() })
}

fn kept(page: &TiffPage, place: usize) -> Tested<Vec<TiffTag>> {
    let own = [tag(273, &[u32::try_from(place)?]), tag(279, &[u32::try_from(page.strip.len())?])];
    let own = own.into_iter().filter(|own| page.tags.iter().all(|given| given.tag != own.tag));
    let mut tags: Vec<TiffTag> = page.tags.iter().cloned().chain(own).collect();
    tags.sort_by_key(|given| given.tag);
    Ok(tags)
}

fn stored(given: &TiffTag) -> StoredTag {
    let halves: Result<Vec<u16>, _> = given.values.iter().map(|value| u16::try_from(*value)).collect();
    let whole = || given.values.iter().flat_map(|value| value.to_le_bytes()).collect();
    halves.map_or_else(
        |_| StoredTag { kind: 4, bytes: whole() },
        |halves| StoredTag { kind: 3, bytes: halves.iter().flat_map(|half| half.to_le_bytes()).collect() },
    )
}

pub(crate) fn tiff_of(pages: &[TiffPage]) -> Tested<Vec<u8>> {
    let mut file = b"II\x2a\0\x08\0\0\0".to_vec();
    for (place, page) in (1..).zip(pages) {
        let count = kept(page, 0)?.len();
        let start = file.len().saturating_add(count.saturating_mul(12)).saturating_add(6);
        let mut behind = page.strip.clone();
        file.extend(u16::try_from(count)?.to_le_bytes());
        for given in kept(page, start)? {
            let StoredTag { kind, bytes } = stored(&given);
            file.extend([given.tag, kind].iter().flat_map(|half| half.to_le_bytes()));
            file.extend(u32::try_from(given.values.len())?.to_le_bytes());
            if bytes.len() > 4 {
                file.extend(u32::try_from(start.saturating_add(behind.len()))?.to_le_bytes());
                behind.extend(bytes);
            } else {
                file.extend(bytes.into_iter().chain([0; 4]).take(4));
            }
        }
        let next = if place == pages.len() { 0 } else { start.saturating_add(behind.len()) };
        file.extend(u32::try_from(next)?.to_le_bytes());
        file.extend(behind);
    }
    Ok(file)
}

impl Bitmap {
    pub(crate) const fn plain(width: i32, height: i32, bits: u16, rows: Vec<u8>) -> Self {
        Self { width, height, bits, packing: 0, after: Vec::new(), colours: 0, rows }
    }

    pub(crate) fn bytes(&self) -> Tested<Vec<u8>> {
        let start = u32::try_from(54_usize.saturating_add(self.after.len()))?;
        let mut file = b"BM\0\0\0\0\0\0\0\0".to_vec();
        file.extend(start.to_le_bytes());
        file.extend(40_u32.to_le_bytes());
        file.extend(self.width.to_le_bytes());
        file.extend(self.height.to_le_bytes());
        file.extend(1_u16.to_le_bytes());
        file.extend(self.bits.to_le_bytes());
        file.extend([self.packing, 0, 0, 0, self.colours, 0].iter().flat_map(|field| field.to_le_bytes()));
        file.extend(&self.after);
        file.extend(&self.rows);
        Ok(file)
    }
}

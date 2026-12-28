use std::iter::repeat_n;

use sift_proto::converting::Message;
use sift_proto::page::DrawnPage;

use crate::office::Tested;
use crate::pdf_kit::undrawn;
use crate::picture_kit::{TOO_LARGE, TOO_MUCH_PACKED, answers, picture, seen, without_text};
use crate::zipped::{archive, listing, raw, refused};

const MOST_NUMBERS: u64 = 67_108_864;
const TOO_MANY: &str = "describes its pages with more than 67,108,864 numbers: save it anew";
const NO_WIDTH: &str = "cannot be decoded: format error: required tag `ImageWidth` not found";
const DESCRIPTION: u16 = 270;
const STRIPS: usize = 131_072;

struct Layout {
    head: &'static [u8],
    count: usize,
    word: usize,
}

const LITTLE: Layout = Layout { head: b"II\x2a\0", count: 2, word: 4 };
const BIG: Layout = Layout { head: b"MM\0\x2a", count: 2, word: 4 };
const LARGE: Layout = Layout { head: b"II\x2b\0\x08\0\0\0", count: 8, word: 8 };

#[derive(Clone, Copy)]
struct Entry {
    tag: u16,
    numbers: u64,
    value: u64,
}

impl Layout {
    fn number(&self, value: u64, width: usize) -> Vec<u8> {
        let mut bytes: Vec<u8> = value.to_le_bytes().into_iter().take(width).collect();
        if self.head.starts_with(b"M") {
            bytes.reverse();
        }
        bytes
    }

    fn directory(&self, entries: &[Entry], next: usize) -> Tested<Vec<u8>> {
        let mut bytes = self.number(u64::try_from(entries.len())?, self.count);
        for entry in entries {
            bytes.extend(self.number(u64::from(entry.tag), 2));
            bytes.extend(self.number(4, 2));
            bytes.extend(self.number(entry.numbers, self.word));
            bytes.extend(self.number(entry.value, self.word));
        }
        bytes.extend(self.number(u64::try_from(next)?, self.word));
        Ok(bytes)
    }

    fn chained(&self, shared: &[u8], directories: usize, entries: &[Entry]) -> Tested<Vec<u8>> {
        let start = self.head.len().saturating_add(self.word).saturating_add(shared.len());
        let length = self.directory(entries, 0)?.len();
        let mut file = self.head.to_vec();
        file.extend(self.number(u64::try_from(start)?, self.word));
        file.extend(shared);
        for place in 1..=directories {
            let next = if place == directories { 0 } else { start.saturating_add(place.saturating_mul(length)) };
            file.extend(self.directory(entries, next)?);
        }
        Ok(file)
    }
}

const fn described(numbers: u64) -> Entry {
    Entry { tag: DESCRIPTION, numbers, value: 0 }
}

fn told(bytes: Vec<u8>) -> Option<String> {
    seen("a.tif", bytes).err().map(|fault| fault.to_string())
}

fn shared_strips(pages: usize) -> Tested<Vec<u8>> {
    let strips = u64::try_from(STRIPS)?;
    let shared: Vec<u8> = repeat_n(8_u32, STRIPS).chain(repeat_n(1, STRIPS)).flat_map(u32::to_le_bytes).collect();
    let one = |tag: u16, value: u64| Entry { tag, numbers: 1, value };
    let list = |tag: u16, value: u64| Entry { tag, numbers: strips, value };
    let sizes = 8_u64.saturating_add(strips.saturating_mul(4));
    let shape = [one(256, 1), one(257, strips), one(258, 8), one(259, 1), one(262, 1)];
    let places = [list(273, 8), one(277, 1), one(278, 1), list(279, sizes)];
    LITTLE.chained(&shared, pages, &[shape.as_slice(), places.as_slice()].concat())
}

#[test]
fn a_tiff_may_describe_its_pages_with_so_many_numbers_and_no_more() -> Tested<()> {
    for layout in [LITTLE, BIG, LARGE] {
        let one = |numbers: u64| layout.chained(&[], 1, &[described(numbers)]);
        assert_eq!(told(one(MOST_NUMBERS.saturating_sub(1))?).as_deref(), Some(NO_WIDTH));
        assert_eq!(told(one(MOST_NUMBERS)?).as_deref(), Some(TOO_MANY));
        let four = |numbers: u64| layout.chained(&[], 4, &[described(numbers), described(0)]);
        assert_eq!(told(four(16_777_214)?).as_deref(), Some(NO_WIDTH));
        assert_eq!(told(four(16_777_215)?).as_deref(), Some(TOO_MANY));
    }
    Ok(())
}

#[test]
fn in_each_layout_a_page_behind_one_that_cannot_be_described_is_drawn() -> Tested<()> {
    for layout in [LITTLE, BIG, LARGE] {
        let shades = layout.head.len().saturating_add(layout.word);
        let first = shades.saturating_add(4);
        let second = first.saturating_add(layout.directory(&[described(0)], 0)?.len());
        let one = |tag: u16, value: u64| Entry { tag, numbers: 1, value };
        let shape = [one(256, 2), one(257, 1), one(258, 8), one(259, 1), one(262, 1)];
        let place = [one(273, u64::try_from(shades)?), one(277, 1), one(278, 1), one(279, 2)];
        let file = [
            layout.head.to_vec(),
            layout.number(u64::try_from(first)?, layout.word),
            vec![7, 200, 0, 0],
            layout.directory(&[described(0)], second)?,
            layout.directory(&[shape.as_slice(), place.as_slice()].concat(), 0)?,
        ];
        let drawn = answers("a.tif", file.concat(), &[1, 2], 100)?;
        let [broken, Message::Drawn { page, .. }] = drawn.as_slice() else { return Err("a page".into()) };
        assert_eq!(broken, &undrawn(1, NO_WIDTH));
        assert_eq!((page.number, page.pixels.as_slice()), (2, &[7, 7, 7, 200, 200, 200][..]));
    }
    Ok(())
}

#[test]
fn a_directory_that_claims_more_entries_than_that_is_refused_before_they_are_read() {
    for claimed in [MOST_NUMBERS.saturating_add(1), u64::MAX] {
        let file = [LARGE.head, &16_u64.to_le_bytes(), &claimed.to_le_bytes()].concat();
        assert_eq!(told(file).as_deref(), Some(TOO_MANY), "{claimed}");
    }
}

#[test]
fn numbers_of_tags_that_are_not_read_do_not_weigh() -> Tested<()> {
    let one = |tag: u16| LITTLE.chained(&[], 1, &[Entry { tag, numbers: MOST_NUMBERS, value: 0 }]);
    for tag in [253, 348, 529, 531] {
        assert_eq!(told(one(tag)?).as_deref(), Some(NO_WIDTH), "{tag}");
    }
    for tag in [254, 347, 530] {
        assert_eq!(told(one(tag)?).as_deref(), Some(TOO_MANY), "{tag}");
    }
    Ok(())
}

#[test]
fn tiles_that_reach_far_beyond_their_picture_are_refused_before_they_are_unpacked() -> Tested<()> {
    let tiled = |wide: u64, rows: u64| -> Tested<Vec<u8>> {
        let tiles = rows.div_ceil(16);
        let shared = vec![0; usize::try_from(tiles)?.saturating_mul(4)];
        let one = |tag: u16, value: u64| Entry { tag, numbers: 1, value };
        let list = |tag: u16| if tiles == 1 { one(tag, 0) } else { Entry { tag, numbers: tiles, value: 8 } };
        let shape = [one(256, 1), one(257, rows), one(258, 8), one(259, 1), one(262, 1), one(277, 1)];
        let places = [one(322, wide), one(323, 16), list(324), list(325)];
        LITTLE.chained(&shared, 1, &[shape.as_slice(), places.as_slice()].concat())
    };
    assert_eq!(seen("a.tif", tiled(8_192, 65_536)?)?, [without_text("", 1)]);
    assert_eq!(told(tiled(8_192, 65_537)?).as_deref(), Some(TOO_LARGE));
    assert_eq!(told(tiled(8_208, 65_536)?).as_deref(), Some(TOO_LARGE));
    assert_eq!(seen("a.tif", tiled(1 << 20, 16)?)?, [without_text("", 1)]);
    assert_eq!(told(tiled((1 << 20) + 16, 16)?).as_deref(), Some(TOO_LARGE));
    Ok(())
}

#[test]
fn a_picture_in_tiles_is_drawn_without_what_reaches_beyond_it() -> Tested<()> {
    let one = |tag: u16, value: u64| Entry { tag, numbers: 1, value };
    let shape = [one(256, 24), one(257, 20), one(258, 8), one(259, 1), one(262, 1), one(277, 1)];
    let list = |tag: u16, value: u64| Entry { tag, numbers: 4, value };
    let places = [one(322, 16), one(323, 16), list(324, 8), list(325, 24)];
    let shades = [10_u8, 90, 170, 250];
    let starts = [40_u32, 296, 552, 808].into_iter().chain(repeat_n(256, 4)).flat_map(u32::to_le_bytes);
    let tiles = shades.into_iter().flat_map(|shade| repeat_n(shade, 256));
    let file = LITTLE.chained(&starts.chain(tiles).collect::<Vec<u8>>(), 1, &[shape.as_slice(), &places].concat())?;
    let line = |left: u8, right: u8| repeat_n(left, 48).chain(repeat_n(right, 24)).collect::<Vec<u8>>();
    let pixels = [line(10, 90).repeat(16), line(170, 250).repeat(4)].concat();
    assert_eq!(picture("a.tif", file, 100)?, DrawnPage { number: 1, part: 0, width: 24, height: 20, pixels });
    Ok(())
}

#[test]
fn a_tiff_whose_tiles_share_their_data_is_drawn_up_to_so_much_of_it() -> Tested<()> {
    let tiled = |tiles: u32| -> Tested<Vec<u8>> {
        let one = |tag: u16, value: u32| Entry { tag, numbers: 1, value: u64::from(value) };
        let count = usize::try_from(tiles)?;
        let shape = [one(256, 16), one(257, tiles.saturating_mul(16)), one(258, 8), one(259, 1), one(262, 1)];
        let list = |tag: u16, value: u32| Entry { numbers: u64::from(tiles), ..one(tag, value) };
        let sizes = tiles.saturating_mul(4).saturating_add(8);
        let places = [one(277, 1), one(322, 16), one(323, 16), list(324, 8), list(325, sizes)];
        let shared: Vec<u8> = repeat_n(8, count).chain(repeat_n(1 << 20, count)).flat_map(u32::to_le_bytes).collect();
        let mut file = LITTLE.chained(&shared, 1, &[shape.as_slice(), &places].concat())?;
        file.resize(8 + (1 << 20), 0);
        Ok(file)
    };
    assert_eq!(picture("a.tif", tiled(384)?, 6_144)?.height, 6_144);
    assert_eq!(answers("a.tif", tiled(385)?, &[1], 6_160)?, [undrawn(1, TOO_MUCH_PACKED)]);
    Ok(())
}

#[test]
fn a_tiff_whose_pages_share_one_long_list_of_strips_is_refused_and_its_neighbour_is_read() -> Tested<()> {
    let pack = archive(&[("scan.tif", &shared_strips(300)?), ("note.txt", b"the pier is open")])?;
    let expected = vec![
        listing("", &["note.txt", "scan.tif"]),
        raw("note.txt", b"the pier is open"),
        refused("scan.tif", TOO_MANY),
    ];
    assert_eq!(seen("pack.zip", pack)?, expected);
    Ok(())
}

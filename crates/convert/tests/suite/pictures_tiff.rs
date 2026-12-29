use sift_core::fields::FieldValue;
use sift_core::page::PageToRead;
use sift_core::page::ReadingCause;
use sift_core::text::Kind;
use sift_proto::block::Piece;
use sift_proto::converting::Message;
use sift_proto::readout::Body;

use crate::office::Tested;
use crate::pdf_kit::undrawn;
use crate::picture_kit::BLACK;
use crate::picture_kit::BLUE;
use crate::picture_kit::GREEN;
use crate::picture_kit::RED;
use crate::picture_kit::TOO_LARGE;
use crate::picture_kit::TiffPage;
use crate::picture_kit::TiffTag;
use crate::picture_kit::WHITE;
use crate::picture_kit::answers;
use crate::picture_kit::gray_page;
use crate::picture_kit::picture;
use crate::picture_kit::seen;
use crate::picture_kit::tag;
use crate::picture_kit::tiff_of;
use crate::picture_kit::unhexed;
use crate::picture_kit::unseen;
use crate::picture_kit::without_text;
use crate::picture_samples::JPEG_TIFF;
use crate::picture_samples::OLD_FAX_TIFF;

const PLAIN: &[u32] = &[1];
pub(crate) const REDUCED: &[u32] = &[1];
const NO_WIDTH: &str = "cannot be decoded: format error: required tag `ImageWidth` not found";

pub(crate) fn holds(what: &str) -> String {
    format!("holds {what}, which sift does not read: save it as PNG")
}

fn page(width: u32, tags: Vec<TiffTag>, strip: &[u8]) -> Tested<TiffPage> {
    Ok(TiffPage { strip: strip.to_vec(), ..gray_page(width, 1, tags)? })
}

fn drawn(width: u32, tags: Vec<TiffTag>, strip: &[u8]) -> Tested<Vec<[u8; 3]>> {
    let shown = picture("a.tif", tiff_of(&[page(width, tags, strip)?])?, 100)?;
    Ok(shown.pixels.as_chunks::<3>().0.to_vec())
}

pub(crate) fn told(bytes: Vec<u8>) -> Option<String> {
    seen("a.tif", bytes).err().map(|fault| fault.to_string())
}

#[test]
fn each_page_of_a_tiff_is_a_page_and_its_small_copies_are_none() -> Tested<()> {
    let pages = || -> Tested<Vec<TiffPage>> {
        Ok(vec![
            gray_page(2, 1, Vec::new())?,
            gray_page(1, 1, vec![tag(254, REDUCED)])?,
            gray_page(3, 2, vec![tag(274, &[6])])?,
            gray_page(9, 9, vec![tag(254, &[4])])?,
            gray_page(5, 1, vec![tag(254, &[2])])?,
        ])
    };
    let file = tiff_of(&pages()?)?;
    assert_eq!(seen("a.tif", file.clone())?, vec![without_text("", 3)]);
    let drawn = answers("a.tif", file, &[2, 3, 4], 100)?;
    let [Message::Drawn { page, .. }, Message::Drawn { page: last, .. }, beyond] = drawn.as_slice() else {
        return Err("two pages and a refusal".into());
    };
    assert_eq!([page.number, page.width, page.height, last.number, last.width, last.height], [2, 2, 3, 3, 5, 1]);
    assert_eq!(beyond, &undrawn(4, "holds no page of that number: sync again"));
    assert_eq!(page.pixels, [3, 0, 4, 1, 5, 2].iter().flat_map(|shade| [*shade; 3]).collect::<Vec<u8>>());
    let only = tiff_of(&[gray_page(1, 1, vec![tag(254, REDUCED)])?])?;
    assert_eq!(seen("a.tif", only)?, vec![without_text("", 1)]);
    Ok(())
}

#[test]
fn shades_of_every_depth_are_read_from_white_or_from_black() -> Tested<()> {
    let of = |bits, light| vec![tag(258, &[bits]), tag(262, &[light])];
    assert_eq!(drawn(2, of(1, 1), &[0b0100_0000])?, [BLACK, WHITE]);
    assert_eq!(drawn(2, of(1, 0), &[0b0100_0000])?, [WHITE, BLACK]);
    assert_eq!(drawn(2, of(4, 1), &[0x3f])?, [[51; 3], WHITE]);
    assert_eq!(drawn(3, of(2, 1), &[0b0001_1000])?, [BLACK, [85; 3], [170; 3]]);
    assert_eq!(drawn(2, of(16, 1), &[1, 200, 255, 255])?, [[200; 3], WHITE]);
    let apart = vec![tag(258, &[8]), tag(262, &[1]), tag(284, &[2])];
    assert_eq!(drawn(2, apart, &[0, 255])?, [BLACK, WHITE]);
    Ok(())
}

#[test]
fn colours_for_the_screen_for_print_and_with_transparency_are_read() -> Tested<()> {
    let of = |light, samples, more: Vec<TiffTag>| {
        [vec![tag(258, &vec![8; usize::from(samples)]), tag(262, &[light]), tag(277, &[u32::from(samples)])], more]
            .concat()
    };
    assert_eq!(drawn(2, of(2, 3_u8, Vec::new()), &[RED, BLUE].concat())?, [RED, BLUE]);
    let shining = [255, 0, 0, 255, 0, 255, 0, 0];
    assert_eq!(drawn(2, of(2, 4, vec![tag(338, &[2])]), &shining)?, [RED, WHITE]);
    assert_eq!(drawn(2, of(1, 2, vec![tag(338, &[2])]), &[0, 255, 0, 0])?, [BLACK, WHITE]);
    let printed = [0, 255, 255, 0, 0, 0, 0, 255, 255, 0, 255, 0];
    assert_eq!(drawn(3, of(5, 4, Vec::new()), &printed)?, [RED, BLACK, GREEN]);
    let video = of(6, 3, vec![tag(530, &[1, 1])]);
    assert_eq!(drawn(2, video, &[255, 128, 128, 0, 128, 128])?, [WHITE, BLACK]);
    let deep = vec![tag(258, &[16; 3]), tag(262, &[2]), tag(277, &[3])];
    assert_eq!(drawn(1, deep, &[255, 255, 0, 0, 0, 0])?, [RED]);
    Ok(())
}

#[test]
fn a_tiff_sift_cannot_read_is_refused_by_what_it_holds() -> Tested<()> {
    let one = |tags| -> Tested<Vec<u8>> { tiff_of(&[gray_page(4, 4, tags)?]) };
    let three = |more| [vec![tag(258, &[8; 3]), tag(262, &[2]), tag(277, &[3])], more].concat();
    let named = [
        (vec![tag(259, &[2])], "a picture packed for the Group 3 fax"),
        (vec![tag(259, &[3])], "a picture packed for the Group 3 fax"),
        (vec![tag(259, &[6])], "a JPEG stored in the old way"),
        (vec![tag(259, &[50_000])], "a picture packed by method 50000"),
        (vec![tag(262, &[3]), tag(320, &[0; 768])], "a palette"),
        (vec![tag(262, &[8]), tag(258, &[8; 3]), tag(277, &[3])], "colours of kind 8"),
        (three(vec![tag(284, &[2]), tag(273, &[8; 3]), tag(279, &[1; 3])]), "colours apart from each other"),
        (vec![tag(258, &[32])], "samples of 32 bits"),
        (vec![tag(258, &[12])], "samples of 12 bits"),
        (vec![tag(258, &[8]), tag(339, &[3])], "samples that are no whole numbers"),
        (vec![tag(258, &[32]), tag(339, &[3])], "samples that are no whole numbers"),
        (vec![tag(258, &[8]), tag(339, &[2])], "samples that are no whole numbers"),
        (vec![tag(258, &[8; 5]), tag(277, &[5])], "5 samples a pixel"),
    ];
    for (tags, what) in named {
        assert_eq!(told(one(tags)?), Some(holds(what)));
    }
    assert_eq!(told(unhexed(OLD_FAX_TIFF)?), Some(holds("a picture packed for the Group 3 fax")));
    Ok(())
}

#[test]
fn pages_that_cannot_be_read_are_named_beside_those_that_can() -> Tested<()> {
    let old = || gray_page(1, 1, vec![tag(259, &[3])]);
    let file = tiff_of(&[
        old()?,
        gray_page(2, 1, Vec::new())?,
        gray_page(1, 1, vec![tag(256, &[1 << 16]), tag(257, &[1 << 16]), tag(278, &[1 << 16])])?,
    ])?;
    let read = seen("a.tif", file.clone())?;
    let [only] = read.as_slice() else { return Err("one document".into()) };
    let counted = |name: &str, value: &str| FieldValue { name: name.to_owned(), value: value.to_owned() };
    let cause = "holds a picture packed for the Group 3 fax, which sift does not read: save it as PNG";
    let fields = [("pages", "3"), ("pages_without_text", "1"), ("pages_unread", "2"), ("unread_cause", cause)];
    assert_eq!(only.fields, fields.map(|(name, value)| counted(name, value)));
    assert_eq!(only.to_read, [PageToRead::whole(2, ReadingCause::Wordless)]);
    let note = "2 of the 3 pages of this file cannot be loaded (page 1, 3: holds a picture packed for the Group 3 fax, \
                which sift does not read: save it as PNG): open the file in a picture viewer to read it whole";
    let piece = Piece { kind: Kind::Paragraph, text: note.to_owned(), place: None, marked: false };
    assert_eq!(only.body, Body::Blocks(vec![piece]));
    let drawn = answers("a.tif", file, &[1, 2, 3], 100)?;
    let [first, Message::Drawn { page, .. }, last] = drawn.as_slice() else { return Err("three answers".into()) };
    assert_eq!((page.number, page.width), (2, 2));
    assert_eq!(first, &undrawn(1, &holds("a picture packed for the Group 3 fax")));
    assert_eq!(last, &undrawn(3, TOO_LARGE));
    Ok(())
}

#[test]
fn a_jpeg_inside_a_tiff_is_held_to_the_same_size() -> Tested<()> {
    let sample = unhexed(JPEG_TIFF)?;
    let start = sample.windows(4).position(|four| four == [0xff, 0xc0, 0, 17]).ok_or("a frame")?;
    let mut vast = sample.clone();
    vast.splice(start.saturating_add(5)..start.saturating_add(9), [0x9c, 0x40, 0x9c, 0x40]);
    assert_eq!(unseen("a.tif", vast)?, TOO_LARGE);
    let mut bare = sample;
    bare.splice(start..start.saturating_add(2), [0xff, 0xfe]);
    assert_eq!(unseen("a.tif", bare)?, "cannot be decoded: its JPEG has no frame");
    Ok(())
}

#[test]
fn a_tiff_whose_pages_run_in_a_ring_or_out_of_the_file_ends_there() -> Tested<()> {
    let one = tiff_of(&[gray_page(1, 1, Vec::new())?])?;
    let end = 10_usize.saturating_add(9 * 12);
    let leading = |to: u32| {
        let mut file = one.clone();
        file.splice(end..end.saturating_add(4), to.to_le_bytes());
        file
    };
    assert_eq!(
        told(leading(8)).as_deref(),
        Some("cannot be decoded: format error: file contained a cycle in the list of IFDs")
    );
    let read = seen("a.tif", leading(9_000))?;
    let [only] = read.as_slice() else { return Err("one document".into()) };
    let counts: Vec<&str> = only.fields.iter().map(|field| field.value.as_str()).collect();
    assert_eq!(
        (counts, only.to_read.len()),
        (vec!["2", "1", "1", "cannot be decoded: failed to fill whole buffer"], 1)
    );
    assert_eq!(told(b"II\x2a\0\x08\0\0\0".to_vec()).as_deref(), Some("cannot be decoded: failed to fill whole buffer"));
    let cut = page(2, vec![tag(258, PLAIN)], &[])?;
    assert_eq!(unseen("a.tif", tiff_of(&[cut])?)?, "cannot be decoded: failed to fill whole buffer");
    Ok(())
}

pub(crate) fn paged(pages: usize, copies: usize) -> Tested<Vec<u8>> {
    let shown = (0..pages).map(|_| gray_page(1, 1, Vec::new()));
    let small = (0..copies).map(|_| gray_page(1, 1, vec![tag(254, REDUCED)]));
    tiff_of(&shown.chain(small).collect::<Tested<Vec<TiffPage>>>()?)
}

#[test]
fn a_tiff_of_more_than_20000_pages_is_refused() -> Tested<()> {
    assert_eq!(told(paged(20_001, 0)?).as_deref(), Some("holds more than 20,000 pages: split it"));
    Ok(())
}

fn without_width() -> Tested<TiffPage> {
    let TiffPage { mut tags, strip } = gray_page(1, 1, Vec::new())?;
    tags.retain(|tag| tag.tag != 256);
    Ok(TiffPage { tags, strip })
}

#[test]
fn pages_behind_first_ones_that_cannot_be_described_are_read_and_drawn() -> Tested<()> {
    let file =
        tiff_of(&[without_width()?, without_width()?, gray_page(2, 1, Vec::new())?, gray_page(3, 1, Vec::new())?])?;
    let read = seen("a.tif", file.clone())?;
    let [only] = read.as_slice() else { return Err("one document".into()) };
    let counted = |name: &str, value: &str| FieldValue { name: name.to_owned(), value: value.to_owned() };
    let fields = [("pages", "4"), ("pages_without_text", "2"), ("pages_unread", "2"), ("unread_cause", NO_WIDTH)];
    assert_eq!(only.fields, fields.map(|(name, value)| counted(name, value)));
    assert_eq!(only.to_read, [3, 4].map(|number| PageToRead::whole(number, ReadingCause::Wordless)));
    let drawn = answers("a.tif", file.clone(), &[1, 2, 3, 4], 100)?;
    let [first, second, Message::Drawn { page: third, .. }, Message::Drawn { page: fourth, .. }] = drawn.as_slice()
    else {
        return Err("two refusals and two pages".into());
    };
    assert_eq!([first, second], [&undrawn(1, NO_WIDTH), &undrawn(2, NO_WIDTH)]);
    assert_eq!([third.number, third.width, fourth.number, fourth.width], [3, 2, 4, 3]);
    assert_eq!(answers("a.tif", file, &[1], 100)?, [undrawn(1, NO_WIDTH)]);
    Ok(())
}

#[test]
fn a_tiff_none_of_whose_pages_can_be_described_is_refused_with_the_first_cause() -> Tested<()> {
    assert_eq!(told(tiff_of(&[without_width()?, without_width()?])?).as_deref(), Some(NO_WIDTH));
    assert_eq!(told(tiff_of(&[without_width()?])?).as_deref(), Some(NO_WIDTH));
    assert_eq!(told(b"II\x2a\0\0\0\0\0".to_vec()).as_deref(), Some("cannot be decoded: failed to fill whole buffer"));
    Ok(())
}

#[test]
fn a_page_whose_description_the_decoder_refuses_ends_nothing() -> Tested<()> {
    let twice = || -> Tested<TiffPage> {
        let TiffPage { mut tags, strip } = gray_page(1, 1, Vec::new())?;
        tags.push(tag(256, PLAIN));
        Ok(TiffPage { tags, strip })
    };
    let file = tiff_of(&[gray_page(2, 1, Vec::new())?, twice()?, gray_page(3, 1, Vec::new())?])?;
    let drawn = answers("a.tif", file, &[1, 3], 100)?;
    let [Message::Drawn { page: first, .. }, Message::Drawn { page: third, .. }] = drawn.as_slice() else {
        return Err("two pages".into());
    };
    assert_eq!([first.width, third.width], [2, 3]);
    Ok(())
}

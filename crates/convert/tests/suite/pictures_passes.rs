use std::iter::once;

use crate::office::Tested;
use crate::picture_kit::{gray_page, picture, seen, tag, tiff_of, unhexed, unseen, without_text};
use crate::picture_samples::{JPEG, PROGRESSIVE_JPEG};

const TOO_OFTEN: &str = "is unpacked in too many passes over its pixels: save it anew";
const TWO_FRAMES: &str = "cannot be decoded: its JPEG has two frames";
const NO_FRAME: &str = "cannot be decoded: its JPEG has no frame";
const STRIPS_AT: u32 = 122;
const BASELINE: u8 = 0xc0;
const PROGRESSIVE: u8 = 0xc2;
const END: [u8; 2] = [0xff, 0xd9];
const NO_SCANS: &[u8] =
    b"\xff\xda\0\x06\0\xff\xda\0\x0a\x01\xff\xda\x01\x08\x01\xff\xda\0\x10\x05\xff\xdb\0\x08\x01\xff\xda\0\x08";

fn segment(mark: u8, held: &[u8]) -> Tested<Vec<u8>> {
    let length = u16::try_from(held.len().saturating_add(2))?;
    Ok([&[0xff, mark], length.to_be_bytes().as_slice(), held].concat())
}

fn framed(coding: u8, sides: [u16; 2], colours: u8) -> Tested<Vec<u8>> {
    let sides = sides.iter().rev().flat_map(|side| side.to_be_bytes());
    let parts = (1..=colours).flat_map(|colour| [colour, 0x11, 0]);
    segment(coding, &once(8).chain(sides).chain([colours]).chain(parts).collect::<Vec<u8>>())
}

fn scan(colours: &[u8]) -> Tested<Vec<u8>> {
    let parts = colours.iter().flat_map(|colour| [*colour, 0]);
    let count = u8::try_from(colours.len())?;
    let mut scan = segment(0xda, &once(count).chain(parts).chain([0, 63, 0]).collect::<Vec<u8>>())?;
    scan.push(0);
    Ok(scan)
}

fn scanned(frame: Vec<u8>, first: &[u8], more: usize) -> Tested<Vec<u8>> {
    Ok([vec![0xff, 0xd8], frame, scan(first)?, scan(&[1])?.repeat(more), END.to_vec()].concat())
}

fn told(bytes: Vec<u8>) -> Option<String> {
    seen("a.jpg", bytes).err().map(|fault| fault.to_string())
}

#[test]
fn a_jpeg_may_go_over_its_pixels_so_often_and_no_more() -> Tested<()> {
    for coding in [BASELINE, PROGRESSIVE] {
        let colour = |more: usize| scanned(framed(coding, [8_192, 4_096], 3)?, &[1, 2], more);
        assert_eq!(seen("a.jpg", colour(62)?)?, [without_text("", 1)], "{coding}");
        assert_eq!(told(colour(63)?).as_deref(), Some(TOO_OFTEN), "{coding}");
    }
    let gray = |more: usize| scanned(framed(PROGRESSIVE, [16_384, 8_192], 1)?, &[1], more);
    assert_eq!(seen("a.jpg", gray(15)?)?, [without_text("", 1)]);
    assert_eq!(told(gray(16)?).as_deref(), Some(TOO_OFTEN));
    Ok(())
}

#[test]
fn a_jpeg_whose_first_scan_holds_all_its_colours_ends_there_whatever_follows() -> Tested<()> {
    let bytes = scanned(framed(BASELINE, [8_192, 4_096], 3)?, &[1, 2, 3], 100)?;
    assert_eq!(seen("a.jpg", bytes)?, [without_text("", 1)]);
    Ok(())
}

#[test]
fn only_what_begins_a_scan_weighs() -> Tested<()> {
    let weighed = |before: &[u8], after: &[u8]| -> Tested<Option<String>> {
        let frame = framed(PROGRESSIVE, [16_384, 8_192], 1)?;
        let rest = [scan(&[1])?.repeat(15), after.to_vec(), END.to_vec()].concat();
        Ok(told([vec![0xff, 0xd8], before.to_vec(), frame, scan(&[1])?, rest].concat()))
    };
    let small = segment(0xe1, &scan(&[1, 2, 3])?.repeat(9))?;
    assert_eq!(weighed(&small, NO_SCANS)?, None);
    for hidden in [small, segment(0xe1, &scan(&[1])?)?, [END.to_vec(), scan(&[1])?].concat()] {
        assert_eq!(weighed(&[], &hidden)?.as_deref(), Some(TOO_OFTEN));
    }
    Ok(())
}

#[test]
fn a_scan_weighs_as_often_as_it_holds_colours() -> Tested<()> {
    for colours in 1..=4_u8 {
        let more = |others: u8| -> Tested<Option<String>> {
            let held: Vec<u8> = (1..=colours).collect();
            let later = [scan(&held)?, scan(&[1])?.repeat(usize::from(others))].concat();
            let frame = framed(PROGRESSIVE, [16_384, 8_192], 1)?;
            Ok(told([vec![0xff, 0xd8], frame, scan(&[1])?, later, END.to_vec()].concat()))
        };
        let others = 15_u8.saturating_sub(colours);
        assert_eq!(more(others)?, None, "{colours}");
        assert_eq!(more(others.saturating_add(1))?.as_deref(), Some(TOO_OFTEN), "{colours}");
    }
    Ok(())
}

#[test]
fn a_mark_that_seems_to_stand_alone_hides_no_frame() -> Tested<()> {
    for mark in [0x01, 0xd0, 0xd7, 0xd8] {
        let true_frame = framed(PROGRESSIVE, [16_000, 16_000], 3)?;
        let decoy =
            [vec![0xff, 0xe5], u16::try_from(true_frame.len().saturating_add(2))?.to_be_bytes().to_vec()].concat();
        let hidden = [segment(mark, &decoy)?, true_frame, framed(BASELINE, [16_000, 16_000], 1)?].concat();
        assert_eq!(told(scanned(hidden, &[1], 0)?).as_deref(), Some(TWO_FRAMES), "{mark}");
    }
    Ok(())
}

#[test]
fn a_progressive_picture_is_drawn_with_all_its_scans() -> Tested<()> {
    let bytes = unhexed(PROGRESSIVE_JPEG)?;
    let marks = bytes.windows(2).filter(|pair| *pair == [0xff, 0xda]).count();
    assert_eq!(marks, 10);
    assert_eq!(picture("a.jpg", bytes, 100)?.width, picture("a.jpg", unhexed(JPEG)?, 100)?.width);
    Ok(())
}

#[test]
fn the_strips_of_a_tiff_weigh_with_all_their_scans_together() -> Tested<()> {
    let refusal = |scans: usize| -> Tested<String> {
        let jpeg = scanned(framed(PROGRESSIVE, [4_096, 1_024], 1)?, &[1], scans.saturating_sub(1))?;
        let [places, lengths] = [STRIPS_AT, u32::try_from(jpeg.len())?].map(|same| {
            let mut each = vec![same; 16];
            each.push(4);
            each
        });
        let shape = vec![tag(259, &[7]), tag(273, &places), tag(278, &[1_024]), tag(279, &lengths)];
        let mut page = gray_page(4_096, 17 * 1_024, shape)?;
        page.strip = jpeg;
        unseen("a.tif", tiff_of(&[page])?)
    };
    assert_eq!(refusal(32)?, NO_FRAME);
    assert_eq!(refusal(33)?, TOO_OFTEN);
    Ok(())
}

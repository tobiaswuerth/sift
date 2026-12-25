use std::iter::repeat_n;

use sift_convert::kind;
use sift_core::num::{at, far, wide};
use sift_proto::message::{Message, Sent};
use sift_testkit::seeded::Seeded;

use crate::mail_build::{attached, headed, mixed};
use crate::msg_build::{TOP_HEADER, standard_msg, texts};
use crate::office::Tested;
use crate::pdf_kit::{drawn_of, unanswered, undrawn, wanted};
use crate::picture_kit::{
    BLACK, BLUE, Bitmap, GREEN, RED, WHITE, alike, answers, corners, inner_picture, picture, pixel, seen, unhexed,
    without_text,
};
use crate::picture_samples::{
    FAX_TIFF, GIF, GRAY_JPEG, JPEG, JPEG_TIFF, LOSSLESS_WEBP, PNG, PRINT_JPEG, PROGRESSIVE_JPEG, TIFF, TURNED_JPEG,
    WEBP,
};
use crate::zipped::{archive, listing};

const NO_PAGE: &str = "holds no page of that number: sync again";
const UNKNOWN: &str = "is no picture of a format sift reads: PNG, JPEG, GIF, WebP, TIFF or BMP";

pub(crate) fn four_corners() -> Bitmap {
    let line = |left: [u8; 3], right: [u8; 3]| {
        let stored = |[red, green, blue]: [u8; 3]| [blue, green, red];
        [stored(left).repeat(12), stored(right).repeat(12)].concat().repeat(8)
    };
    Bitmap::plain(24, 16, 24, [line(BLUE, BLACK), line(RED, GREEN)].concat())
}

#[test]
fn each_ending_of_a_picture_is_one_kind() {
    for name in ["a.png", "a.jpg", "a.jpeg", "a.gif", "a.webp", "a.tif", "a.tiff", "a.bmp", "A.PNG"] {
        let found = kind(name).map(|kind| (kind.name, kind.version, kind.nests));
        assert_eq!(found, Some(("picture".to_owned(), 6, false)), "{name}");
    }
    assert_eq!(kind("a.heic"), None);
}

#[test]
fn a_picture_of_each_format_is_one_page_without_text_and_is_drawn_from_its_upper_left_corner() -> Tested<()> {
    let samples = [
        ("a.png", PNG),
        ("a.jpg", JPEG),
        ("a.jpeg", PROGRESSIVE_JPEG),
        ("a.gif", GIF),
        ("a.webp", WEBP),
        ("b.webp", LOSSLESS_WEBP),
        ("a.tif", TIFF),
        ("a.tiff", JPEG_TIFF),
    ];
    for (name, sample) in samples {
        assert_eq!(seen(name, unhexed(sample)?)?, vec![without_text("", 1)], "{name}");
        let page = picture(name, unhexed(sample)?, 100)?;
        assert_eq!((page.number, page.width, page.height), (1, 24, 16), "{name}");
        let shown = corners(&page)?;
        assert!(alike(&shown, &[RED, GREEN, BLUE, BLACK]), "{name}: {shown:?}");
    }
    assert_eq!(seen("a.bmp", four_corners().bytes()?)?, vec![without_text("", 1)]);
    assert_eq!(corners(&picture("a.bmp", four_corners().bytes()?, 100)?)?, vec![RED, GREEN, BLUE, BLACK]);
    Ok(())
}

#[test]
fn a_picture_without_colour_and_one_for_print_are_drawn_in_their_shades() -> Tested<()> {
    let gray = corners(&picture("a.jpg", unhexed(GRAY_JPEG)?, 100)?)?;
    assert!(alike(&gray, &[[76; 3], [150; 3], [29; 3], BLACK]), "{gray:?}");
    let fax = corners(&picture("a.tif", unhexed(FAX_TIFF)?, 100)?)?;
    assert_eq!(fax, vec![BLACK, WHITE, BLACK, BLACK]);
    let print = corners(&picture("a.jpg", unhexed(PRINT_JPEG)?, 100)?)?;
    assert!(alike(&print, &[RED, GREEN, BLUE, BLACK]), "{print:?}");
    Ok(())
}

#[test]
fn what_a_picture_holds_decides_its_format_and_not_its_name() -> Tested<()> {
    let page = picture("a.jpg", unhexed(PNG)?, 100)?;
    assert_eq!(corners(&page)?, vec![RED, GREEN, BLUE, BLACK]);
    let sound = b"RIFF\x24\0\0\0WAVEfmt \x10\0\0\0".to_vec();
    for bytes in [Vec::new(), b"Harbor lights".to_vec(), vec![0; 64], sound] {
        let told = seen("a.png", bytes.clone()).err().map(|fault| fault.to_string());
        assert_eq!(told.as_deref(), Some(UNKNOWN));
        assert_eq!(answers("a.png", bytes, &[1], 100)?, unanswered(UNKNOWN));
    }
    Ok(())
}

#[test]
fn a_picture_is_drawn_upright_as_the_camera_recorded_it() -> Tested<()> {
    let page = picture("a.jpg", unhexed(TURNED_JPEG)?, 100)?;
    let shown = corners(&page)?;
    assert_eq!((page.width, page.height), (16, 24));
    assert!(alike(&shown, &[BLUE, RED, BLACK, GREEN]), "{shown:?}");
    let mut unknown = unhexed(TURNED_JPEG)?;
    let order = unknown.windows(6).position(|held| held == b"Exif\0\0").ok_or("a record")?.saturating_add(6);
    unknown.splice(order..order.saturating_add(2), *b"XX");
    let lying = picture("a.jpg", unknown, 100)?;
    assert_eq!((lying.width, lying.height), (page.height, page.width));
    Ok(())
}

#[test]
fn a_picture_has_one_page_and_no_other() -> Tested<()> {
    let told = answers("a.png", unhexed(PNG)?, &[1, 2, 9], 100)?;
    assert_eq!(told.get(1..), Some([undrawn(2, NO_PAGE), undrawn(9, NO_PAGE)].as_slice()));
    assert_eq!(answers("a.png", unhexed(PNG)?, &[], 100)?, Vec::new());
    assert_eq!(answers("a.log", b"Harbor".to_vec(), &[1], 100)?, unanswered("has no pages that can be drawn"));
    Ok(())
}

#[test]
fn a_picture_inside_an_archive_is_a_document_of_its_own_and_is_drawn_from_there() -> Tested<()> {
    let (pier, quay) = (unhexed(PNG)?, unhexed(JPEG)?);
    let held = archive(&[("photos/pier.png", &pier), ("quay.jpg", &quay)])?;
    let expected = vec![
        listing("", &["photos/pier.png", "quay.jpg"]),
        inner_picture("photos/pier.png", &pier),
        inner_picture("quay.jpg", &quay),
    ];
    assert_eq!(seen("photos.zip", held.clone())?, expected);
    let drawn = drawn_of("photos.zip", Sent::Bytes(held), wanted("photos/pier.png", &[1], 100))?;
    let [Message::Drawn { id: 7, page }] = drawn.as_slice() else { return Err(format!("{drawn:?}").into()) };
    assert_eq!(corners(page)?, vec![RED, GREEN, BLUE, BLACK]);
    Ok(())
}

#[test]
fn a_picture_attached_to_a_message_is_a_document_of_its_own() -> Tested<()> {
    let picture = unhexed(PNG)?;
    let letter = mixed("outer", &headed(&[]), "Tides.\r\n", &[attached("pier.png", "image/png", &picture)]);
    let note = standard_msg("", TOP_HEADER).attachment("", 0, &texts("pier.png", &picture)).build()?;
    for (name, message) in [("letter.eml", letter), ("note.msg", note)] {
        let read = seen(name, message.clone())?;
        assert_eq!(read.get(1..), Some(&[inner_picture("pier.png", &picture)][..]), "{name}");
        let drawn = drawn_of(name, Sent::Bytes(message), wanted("pier.png", &[1], 100))?;
        let [Message::Drawn { id: 7, page }] = drawn.as_slice() else { return Err(format!("{drawn:?}").into()) };
        assert_eq!((page.width, page.height), (24, 16), "{name}");
    }
    Ok(())
}

#[test]
fn a_picture_is_made_smaller_to_the_longest_side_asked_for_and_never_larger() -> Tested<()> {
    for (longest, width, height) in [(1, 1, 1), (12, 12, 8), (23, 23, 15), (24, 24, 16), (25, 24, 16), (9000, 24, 16)] {
        let page = picture("a.bmp", four_corners().bytes()?, longest)?;
        assert_eq!((page.width, page.height), (width, height), "{longest}");
    }
    let half = picture("a.bmp", four_corners().bytes()?, 12)?;
    assert_eq!(corners(&half)?, vec![RED, GREEN, BLUE, BLACK]);
    let third = picture("a.bmp", four_corners().bytes()?, 3)?;
    assert_eq!((third.width, third.height), (3, 2));
    assert_eq!(pixel(&third, 1, 0)?, [128, 128, 0]);
    Ok(())
}

#[test]
fn a_picture_too_narrow_or_too_large_at_the_size_asked_for_is_not_drawn() -> Tested<()> {
    let line = Bitmap::plain(200, 1, 24, vec![0; 600]).bytes()?;
    let narrow = "is less than one pixel wide at the size asked for";
    assert_eq!(answers("a.bmp", line.clone(), &[1], 99)?, vec![undrawn(1, narrow)]);
    assert_eq!(answers("a.bmp", line.clone(), &[1], 0)?, vec![undrawn(1, narrow)]);
    assert_eq!(picture("a.bmp", line.clone(), 100)?.pixels.len(), 300);
    assert_eq!(picture("a.bmp", line, 200)?.pixels.len(), 600);
    let beyond = "holds more than 4,194,304 pixels at the size asked for: ask for a shorter longest side";
    let square = Bitmap::plain(2049, 2049, 1, vec![0; 260 * 2049]).bytes()?;
    assert_eq!(answers("a.bmp", square.clone(), &[1], 2049)?, vec![undrawn(1, beyond)]);
    assert_eq!(picture("a.bmp", square, 2048)?.pixels.len(), 12_582_912);
    Ok(())
}

fn averaged(stored: &[u8], from: [usize; 2], to: [usize; 2]) -> Tested<Vec<u8>> {
    let ([width, height], [narrow, low]) = (from, to);
    let enlarged = stored.as_chunks::<3>().0.chunks(width).flat_map(|row| {
        let long: Vec<[u8; 3]> = row.iter().flat_map(|pixel| repeat_n(*pixel, narrow)).collect();
        repeat_n(long, low)
    });
    let enlarged: Vec<Vec<[u8; 3]>> = enlarged.collect();
    let mut means = Vec::new();
    for rows in enlarged.chunks(height) {
        for across in 0..narrow {
            let cell = rows.iter().filter_map(|row| row.chunks(width).nth(across)).flatten();
            let count = cell.clone().count();
            for colour in 0..3 {
                let sum = cell.clone().filter_map(|pixel| pixel.get(colour)).map(|shade| usize::from(*shade)).sum();
                means.push(u8::try_from((count / 2).saturating_add(sum).checked_div(count).ok_or("an area")?)?);
            }
        }
    }
    Ok(means)
}

#[test]
fn a_smaller_picture_holds_the_mean_of_the_area_behind_each_pixel() -> Tested<()> {
    let mut drawn = Seeded::new(439);
    for _ in 0..60 {
        let from = [drawn.below(14), drawn.below(14)].map(|side| far(side.saturating_add(4)));
        let [width, height] = from;
        let longest = u16::try_from(drawn.below(wide(width.max(height))).saturating_add(4))?;
        let line = width.saturating_mul(3);
        let shades = drawn.bytes(line.saturating_mul(height));
        let rows = shades.chunks(line).flat_map(|row| {
            let stored = row.as_chunks::<3>().0.iter().flat_map(|[red, green, blue]| [*blue, *green, *red]);
            stored.chain(repeat_n(0, line.next_multiple_of(4).saturating_sub(line))).collect::<Vec<u8>>()
        });
        let upside = i32::try_from(height)?.saturating_neg();
        let bitmap = Bitmap::plain(i32::try_from(width)?, upside, 24, rows.collect());
        let page = picture("a.bmp", bitmap.bytes()?, longest)?;
        let to = [at(page.width), at(page.height)];
        assert_eq!(page.pixels, averaged(&shades, from, to)?, "{from:?} to {to:?}");
    }
    Ok(())
}

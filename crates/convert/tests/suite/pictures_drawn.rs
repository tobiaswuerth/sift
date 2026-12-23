use std::borrow::Cow;
use std::io::Write;

use crate::office::Tested;
use crate::picture_kit::{BLACK, BLUE, CUT, GREEN, RED, WHITE, picture, pixel, unseen};

const TURNED_RECORDS: [&[u8]; 2] = [
    b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x08\0\0\0\0\0\0",
    b"II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x08\0\0\0\0\0\0\0",
];

struct Portable<'a> {
    info: png::Info<'a>,
    data: &'a [u8],
}

fn described<'a>(width: u32, height: u32, colour: png::ColorType, depth: png::BitDepth) -> png::Info<'a> {
    let mut info = png::Info::with_size(width, height);
    info.color_type = colour;
    info.bit_depth = depth;
    info
}

impl Portable<'_> {
    fn bytes(self) -> Tested<Vec<u8>> {
        let mut file = Vec::new();
        let mut writer = png::Encoder::with_info(&mut file, self.info)?.write_header()?;
        writer.write_image_data(self.data)?;
        writer.finish()?;
        Ok(file)
    }
}

fn row(bytes: Vec<u8>, count: u32) -> Tested<Vec<[u8; 3]>> {
    let page = picture("a.png", bytes, 100)?;
    (0..count).map(|across| pixel(&page, across, 0)).collect()
}

#[test]
fn what_shines_through_a_picture_is_white() -> Tested<()> {
    let info = described(4, 1, png::ColorType::Rgba, png::BitDepth::Eight);
    let data = [255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 128, 0, 0, 255, 255];
    assert_eq!(row(Portable { info, data: &data }.bytes()?, 4)?, vec![RED, WHITE, [127; 3], BLUE]);
    let gray = described(3, 1, png::ColorType::GrayscaleAlpha, png::BitDepth::Eight);
    let shades = [0, 255, 0, 0, 100, 51];
    assert_eq!(row(Portable { info: gray, data: &shades }.bytes()?, 3)?, vec![BLACK, WHITE, [224; 3]]);
    Ok(())
}

#[test]
fn shades_of_every_depth_and_colours_of_a_palette_are_read() -> Tested<()> {
    let bits = described(8, 1, png::ColorType::Grayscale, png::BitDepth::One);
    let striped = row(Portable { info: bits, data: &[0b1010_0000] }.bytes()?, 4)?;
    assert_eq!(striped, vec![WHITE, BLACK, WHITE, BLACK]);
    let deep = described(2, 1, png::ColorType::Grayscale, png::BitDepth::Sixteen);
    assert_eq!(row(Portable { info: deep, data: &[0x80, 0x01, 0xff, 0xff] }.bytes()?, 2)?, vec![[128; 3], WHITE]);
    let mut palette = described(4, 1, png::ColorType::Indexed, png::BitDepth::Two);
    palette.palette = Some(Cow::Borrowed(&[255, 0, 0, 0, 255, 0, 0, 0, 255]));
    palette.trns = Some(Cow::Borrowed(&[255, 0]));
    let shown = row(Portable { info: palette, data: &[0b0001_1000] }.bytes()?, 4)?;
    assert_eq!(shown, vec![RED, WHITE, BLUE, RED]);
    Ok(())
}

#[test]
fn a_picture_stored_in_passes_is_put_together() -> Tested<()> {
    let mut info = described(3, 3, png::ColorType::Grayscale, png::BitDepth::Eight);
    info.interlaced = true;
    let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    let passes: [&[u8]; 4] = [&[0, 1], &[0, 3, 0, 7, 9], &[0, 2, 0, 8], &[0, 4, 5, 6]];
    packed.write_all(&passes.concat())?;
    let mut file = Vec::new();
    let mut writer = png::Encoder::with_info(&mut file, info)?.write_header()?;
    writer.write_chunk(png::chunk::IDAT, &packed.finish()?)?;
    drop(writer);
    let page = picture("a.png", file, 100)?;
    let expected = (1..=9_u8).flat_map(|shade| [shade; 3]).collect::<Vec<u8>>();
    assert_eq!((page.width, page.height, page.pixels), (3, 3, expected));
    Ok(())
}

#[test]
fn a_moving_picture_is_its_first_frame() -> Tested<()> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 1, 1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_animated(2, 0)?;
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&GREEN)?;
    writer.write_image_data(&RED)?;
    writer.finish()?;
    assert_eq!(row(file, 1)?, vec![GREEN]);
    let frames = [gif_frame([0, 0], [2, 1], &[1, 1]), gif_frame([0, 0], [2, 1], &[2, 2])];
    let page = picture("a.gif", graphics([2, 1], &frames)?, 100)?;
    assert_eq!(page.pixels, GREEN.repeat(2));
    Ok(())
}

#[test]
fn the_turn_a_camera_recorded_is_read_from_a_png_too_in_either_order_of_bytes() -> Tested<()> {
    for record in TURNED_RECORDS {
        let mut info = described(2, 1, png::ColorType::Rgb, png::BitDepth::Eight);
        info.exif_metadata = Some(Cow::Borrowed(record));
        let page = picture("a.png", Portable { info, data: &[RED, BLUE].concat() }.bytes()?, 100)?;
        assert_eq!((page.width, page.height, page.pixels), (1, 2, [BLUE, RED].concat()));
    }
    Ok(())
}

fn gif_frame(place: [u16; 2], size: [u16; 2], signs: &[u8]) -> gif::Frame<'_> {
    let ([left, top], [width, height]) = (place, size);
    gif::Frame { left, top, width, height, transparent: Some(0), buffer: Cow::Borrowed(signs), ..gif::Frame::default() }
}

fn graphics(screen: [u16; 2], frames: &[gif::Frame<'_>]) -> Tested<Vec<u8>> {
    let mut file = Vec::new();
    let palette = [RED, GREEN, BLUE, BLACK].concat();
    let mut encoder = gif::Encoder::new(&mut file, screen[0], screen[1], &palette)?;
    for frame in frames {
        encoder.write_frame(frame)?;
    }
    drop(encoder);
    Ok(file)
}

#[test]
fn a_frame_smaller_than_its_picture_lies_at_its_place_on_white() -> Tested<()> {
    let page = picture("a.gif", graphics([3, 2], &[gif_frame([1, 1], [2, 1], &[0, 2])])?, 100)?;
    assert_eq!((page.width, page.height), (3, 2));
    assert_eq!(page.pixels, [WHITE, WHITE, WHITE, WHITE, WHITE, BLUE].concat());
    let beyond = picture("a.gif", graphics([2, 1], &[gif_frame([1, 0], [2, 2], &[2, 1, 1, 1])])?, 100)?;
    assert_eq!((beyond.width, beyond.height, beyond.pixels), (2, 1, [WHITE, BLUE].concat()));
    let bare = [graphics([2, 1], &[])?, b";".to_vec()].concat();
    assert_eq!(unseen("a.gif", bare)?, CUT);
    Ok(())
}

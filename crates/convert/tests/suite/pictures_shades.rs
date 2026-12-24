use crate::office::Tested;
use crate::picture_kit::{
    BLACK, Bitmap, GREEN, RED, TOO_LARGE, TiffPage, TiffTag, WHITE, alike, corners, gray_page, picture, seen, tag,
    tiff_of, unhexed, unseen, without_text,
};
use crate::picture_samples::{GRAY_JPEG, JPEG, LOSSLESS_WEBP, PRINT_JPEG, TURNED_JPEG};

const TURNED: [[usize; 4]; 8] =
    [[0, 1, 2, 3], [1, 0, 3, 2], [3, 2, 1, 0], [2, 3, 0, 1], [0, 2, 1, 3], [2, 0, 3, 1], [3, 1, 2, 0], [1, 3, 0, 2]];
const EXIF_TAG: [u8; 8] = [0x12, 0x01, 3, 0, 1, 0, 0, 0];

fn drawn(width: u32, height: u32, tags: Vec<TiffTag>, strip: &[u8]) -> Tested<Vec<[u8; 3]>> {
    let page = TiffPage { strip: strip.to_vec(), ..gray_page(width, height, tags)? };
    Ok(picture("a.tif", tiff_of(&[page])?, 100)?.pixels.as_chunks::<3>().0.to_vec())
}

fn samples(light: u32, count: u32, more: Vec<TiffTag>) -> Vec<TiffTag> {
    let bits = (0..count).map(|_| 8).collect::<Vec<u32>>();
    [vec![tag(258, &bits), tag(262, &[light]), tag(277, &[count])], more].concat()
}

#[test]
fn a_page_is_turned_as_each_of_the_eight_orientations_says_and_by_no_other_number() -> Tested<()> {
    let expected: [&[u8]; 8] = [
        &[0, 1, 2, 3, 4, 5],
        &[2, 1, 0, 5, 4, 3],
        &[5, 4, 3, 2, 1, 0],
        &[3, 4, 5, 0, 1, 2],
        &[0, 3, 1, 4, 2, 5],
        &[3, 0, 4, 1, 5, 2],
        &[5, 2, 4, 1, 3, 0],
        &[2, 5, 1, 4, 0, 3],
    ];
    for (orientation, shades) in (1..).zip(expected) {
        let page = picture("a.tif", tiff_of(&[gray_page(3, 2, vec![tag(274, &[orientation])])?])?, 100)?;
        let sides = if orientation < 5 { (3, 2) } else { (2, 3) };
        assert_eq!((page.width, page.height), sides, "{orientation}");
        let red: Vec<u8> = page.pixels.iter().step_by(3).copied().collect();
        assert_eq!(red, shades, "{orientation}");
    }
    for unknown in [0, 9, 65_535] {
        let page = picture("a.tif", tiff_of(&[gray_page(3, 2, vec![tag(274, &[unknown])])?])?, 100)?;
        assert_eq!((page.width, page.height), (3, 2), "{unknown}");
    }
    Ok(())
}

fn permuted(upright: &[[u8; 3]], order: [usize; 4]) -> Tested<Vec<[u8; 3]>> {
    order.iter().map(|at| Ok(*upright.get(*at).ok_or("a corner")?)).collect()
}

#[test]
fn a_photograph_is_turned_as_its_record_says() -> Tested<()> {
    let sample = unhexed(TURNED_JPEG)?;
    let at = sample.windows(2).position(|two| two == [0x01, 0x12] || two == [0x12, 0x01]).ok_or("an orientation")?;
    let turned = |orientation: u8| {
        let mut bytes = sample.clone();
        let most_first = bytes.get(at) == Some(&1);
        let value = if most_first { [0, orientation] } else { [orientation, 0] };
        bytes.splice(at.saturating_add(8)..at.saturating_add(10), value);
        corners(&picture("a.jpg", bytes, 100)?)
    };
    let upright = turned(1)?;
    for (orientation, order) in (1..).zip(TURNED) {
        let shown = turned(orientation)?;
        assert!(alike(&shown, &permuted(&upright, order)?), "{orientation}: {shown:?} of {upright:?}");
    }
    Ok(())
}

fn chunk(name: [u8; 4], held: &[u8]) -> Tested<Vec<u8>> {
    let mut bytes = [&name[..], &u32::try_from(held.len())?.to_le_bytes(), held].concat();
    bytes.resize(bytes.len().next_multiple_of(2), 0);
    Ok(bytes)
}

fn webp(flags: u8, width: u32, height: u32, chunks: &[Vec<u8>]) -> Tested<Vec<u8>> {
    let side = |side: u32| side.saturating_sub(1).to_le_bytes().into_iter().take(3).collect::<Vec<u8>>();
    let head = chunk(*b"VP8X", &[vec![flags, 0, 0, 0], side(width), side(height)].concat())?;
    chunk(*b"RIFF", &[b"WEBP".to_vec(), head, chunks.concat()].concat())
}

#[test]
fn a_web_picture_with_a_record_is_turned_and_a_moving_one_shows_its_first_frame() -> Tested<()> {
    let sample = unhexed(LOSSLESS_WEBP)?;
    let still = sample.get(12..).ok_or("a chunk")?.to_vec();
    let upright = picture("a.webp", sample, 100)?;
    let seen = corners(&upright)?;
    for (orientation, order) in (1_u8..).zip(TURNED) {
        let record = [&b"II\x2a\0\x08\0\0\0\x01\0"[..], &EXIF_TAG, &[orientation, 0, 0, 0], &[0; 4]].concat();
        let file = webp(0x08, upright.width, upright.height, &[still.clone(), chunk(*b"EXIF", &record)?])?;
        let shown = corners(&picture("a.webp", file, 100)?)?;
        assert_eq!(shown, permuted(&seen, order)?, "{orientation}");
    }
    let side = |side: u32| side.saturating_sub(1).to_le_bytes().into_iter().take(3).collect::<Vec<u8>>();
    let place = [vec![0; 6], side(upright.width), side(upright.height), vec![100, 0, 0, 0]].concat();
    let frame = chunk(*b"ANMF", &[place, still].concat())?;
    let moving = webp(0x02, upright.width, upright.height, &[chunk(*b"ANIM", &[0; 6])?, frame.clone(), frame])?;
    assert_eq!(picture("a.webp", moving, 100)?.pixels, upright.pixels);
    Ok(())
}

#[test]
fn a_web_picture_is_held_to_the_memory_its_kind_needs() -> Tested<()> {
    let of = |name: &[u8; 4], held: &[u8], width: u32, height: u32| -> Tested<Option<String>> {
        let file = webp(0, width, height, &[chunk(*name, held)?])?;
        Ok(seen("a.webp", file).err().map(|fault| fault.to_string()))
    };
    let lossless = [0x2f, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(of(b"VP8L", &lossless, 8192, 4096)?, None);
    assert_eq!(of(b"VP8L", &lossless, 8192, 4097)?.as_deref(), Some(TOO_LARGE));
    let photograph = [0x10, 0, 0, 0x9d, 0x01, 0x2a, 1, 0, 1, 0];
    assert_eq!(of(b"VP8 ", &photograph, 8192, 9830)?, None);
    assert_eq!(of(b"VP8 ", &photograph, 8192, 9831)?.as_deref(), Some(TOO_LARGE));
    Ok(())
}

#[test]
fn the_colours_of_a_video_are_those_of_the_standard() -> Tested<()> {
    let cases = [
        ([100, 150, 200], [201, 41, 139]),
        ([255, 255, 255], [255, 121, 255]),
        ([0, 0, 0], [0, 135, 0]),
        ([76, 85, 255], [254, 0, 0]),
        ([150, 44, 21], [0, 255, 1]),
        ([128, 129, 127], [127, 128, 130]),
    ];
    for (told, shown) in cases {
        let tags = samples(6, 3, vec![tag(530, &[1, 1])]);
        assert_eq!(drawn(1, 1, tags, &told)?, [shown], "{told:?}");
    }
    Ok(())
}

#[test]
fn shades_between_none_and_all_keep_their_place_in_every_mask() -> Tested<()> {
    let masked = |bits: u16, masks: [u32; 3], rows: &[u8]| -> Tested<Vec<[u8; 3]>> {
        let after = masks.iter().flat_map(|mask| mask.to_le_bytes()).collect();
        let bitmap = Bitmap { packing: 3, after, ..Bitmap::plain(1, 1, bits, rows.to_vec()) };
        Ok(picture("a.bmp", bitmap.bytes()?, 100)?.pixels.as_chunks::<3>().0.to_vec())
    };
    let pixel = (16_u16 << 11 | 32 << 5 | 8).to_le_bytes();
    assert_eq!(masked(16, [0xf800, 0x07e0, 0x001f], &[pixel[0], pixel[1], 0, 0])?, [[131, 129, 65]]);
    let deep = (100_u32 << 20 | 512 << 10 | 1023).to_le_bytes();
    assert_eq!(masked(32, [0x3ff0_0000, 0x000f_fc00, 0x3ff], &deep)?, [[24, 127, 255]]);
    Ok(())
}

#[test]
fn a_sample_of_unknown_meaning_beside_the_colours_is_passed_over() -> Tested<()> {
    let unknown = || vec![tag(338, &[0])];
    assert_eq!(drawn(2, 1, samples(2, 4, unknown()), &[255, 0, 0, 0, 0, 255, 0, 9])?, [RED, GREEN]);
    assert_eq!(drawn(2, 1, samples(1, 2, unknown()), &[0, 0, 200, 0])?, [BLACK, [200; 3]]);
    assert_eq!(drawn(2, 1, samples(1, 2, vec![tag(338, &[1])]), &[0, 0, 0, 255])?, [WHITE, BLACK]);
    Ok(())
}

#[test]
fn bits_that_run_from_the_right_are_not_shown_mirrored() -> Tested<()> {
    let reason = "holds bits that run from right to left, which sift does not read: save it as PNG";
    let from_right = || tag(266, &[2]);
    for tags in [vec![tag(258, &[1])], vec![tag(258, &[1]), tag(259, &[4])], Vec::new()] {
        let page = gray_page(8, 1, [tags, vec![from_right()]].concat())?;
        assert_eq!(seen("a.tif", tiff_of(&[page])?).err().map(|fault| fault.to_string()).as_deref(), Some(reason));
    }
    assert_eq!(drawn(2, 1, vec![tag(258, &[1]), tag(266, &[1])], &[0b0100_0000])?, [BLACK, WHITE]);
    let gray = picture("a.jpg", unhexed(GRAY_JPEG)?, 100)?;
    let tags = vec![tag(259, &[7]), from_right()];
    let page = TiffPage { strip: unhexed(GRAY_JPEG)?, ..gray_page(gray.width, gray.height, tags)? };
    assert_eq!(picture("a.tif", tiff_of(&[page])?, 100)?.pixels, gray.pixels);
    Ok(())
}

#[test]
fn a_page_of_a_tiff_is_held_to_the_memory_its_samples_need() -> Tested<()> {
    let listed = |height: u32| -> Tested<Option<String>> {
        let sides = vec![tag(256, &[16_384]), tag(257, &[height]), tag(278, &[height])];
        let page = TiffPage { strip: Vec::new(), ..gray_page(1, 1, samples(2, 3, sides))? };
        Ok(seen("a.tif", tiff_of(&[page])?).err().map(|fault| fault.to_string()))
    };
    assert_eq!(listed(8192)?, None);
    assert_eq!(listed(8193)?.as_deref(), Some(TOO_LARGE));
    Ok(())
}

#[test]
fn a_jpeg_inside_a_tiff_counts_every_sample_it_unpacks_beside_those_of_the_page() -> Tested<()> {
    let of = |sample: &str, light: u32, count: u32, height: u16| -> Tested<TiffPage> {
        let mut strip = unhexed(sample)?;
        let start = strip.windows(3).position(|three| three == [0xff, 0xc0, 0]).ok_or("a frame")?;
        let frame = [height.to_be_bytes(), 8192_u16.to_be_bytes()].concat();
        strip.splice(start.saturating_add(5)..start.saturating_add(9), frame);
        let height = u32::from(height);
        let sides = vec![tag(256, &[8192]), tag(257, &[height]), tag(278, &[height]), tag(259, &[7])];
        Ok(TiffPage { strip, ..gray_page(1, 1, samples(light, count, sides))? })
    };
    for page in [of(PRINT_JPEG, 5, 4, 8192)?, of(JPEG, 1, 1, 12_800)?] {
        let file = tiff_of(&[page])?;
        assert_eq!(seen("a.tif", file.clone())?, vec![without_text("", 1)]);
        assert_eq!(unseen("a.tif", file)?, TOO_LARGE);
    }
    Ok(())
}

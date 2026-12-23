use crate::office::Tested;
use crate::pdf_kit::undrawn;
use crate::picture_kit::{BLACK, BLUE, Bitmap, CUT, GREEN, RED, WHITE, answers, picture, seen, unhexed};

const PALETTE: [u8; 16] = [0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0];

fn drawn(bitmap: &Bitmap) -> Tested<Vec<[u8; 3]>> {
    let page = picture("a.bmp", bitmap.bytes()?, 100)?;
    Ok(page.pixels.as_chunks::<3>().0.to_vec())
}

fn listed(width: i32, height: i32, bits: u16, rows: &[u8]) -> Bitmap {
    Bitmap { after: PALETTE.to_vec(), colours: 4, ..Bitmap::plain(width, height, bits, rows.to_vec()) }
}

fn masked(bits: u16, masks: &[u32], rows: &[u8]) -> Bitmap {
    let after = masks.iter().flat_map(|mask| mask.to_le_bytes()).collect();
    Bitmap { packing: 3, after, ..Bitmap::plain(2, 1, bits, rows.to_vec()) }
}

#[test]
fn indexes_of_one_four_and_eight_bits_take_their_colour_from_the_palette() -> Tested<()> {
    let two = [RED, GREEN, RED];
    assert_eq!(drawn(&listed(3, 1, 1, &[0b0100_0000, 0, 0, 0]))?, two);
    assert_eq!(drawn(&listed(3, 1, 4, &[0x01, 0x20, 0, 0]))?, [RED, GREEN, BLUE]);
    assert_eq!(drawn(&listed(3, 1, 8, &[3, 2, 1, 0]))?, [BLACK, BLUE, GREEN]);
    assert_eq!(drawn(&listed(2, 1, 8, &[4, 255, 0, 0]))?, [BLACK, BLACK]);
    let whole = Bitmap { after: [0, 0, 255, 0].repeat(256), ..Bitmap::plain(1, 1, 8, vec![255, 0, 0, 0]) };
    assert_eq!(drawn(&whole)?, [RED]);
    Ok(())
}

#[test]
fn colours_of_sixteen_and_thirty_two_bits_are_read_by_their_masks() -> Tested<()> {
    let plain = Bitmap::plain(2, 1, 16, vec![0x00, 0x7c, 0xff, 0x7f]);
    assert_eq!(drawn(&plain)?, [RED, WHITE]);
    assert_eq!(drawn(&masked(16, &[0xf800, 0x07e0, 0x001f], &[0xe0, 0x07, 0x1f, 0x00]))?, [GREEN, BLUE]);
    let loose = Bitmap::plain(2, 1, 32, vec![0, 0, 255, 0, 255, 0, 0, 9]);
    assert_eq!(drawn(&loose)?, [RED, BLUE]);
    assert_eq!(drawn(&masked(32, &[0xff, 0xff00, 0x00ff_0000], &[255, 0, 0, 0, 0, 0, 255, 0]))?, [RED, BLUE]);
    assert_eq!(drawn(&masked(32, &[0, 0xff00, 0x00ff_0000], &[255, 255, 0, 0, 0, 0, 255, 0]))?, [GREEN, BLUE]);
    Ok(())
}

fn with_alpha(rows: &[u8]) -> Tested<Vec<u8>> {
    let mut file = Bitmap { packing: 3, ..Bitmap::plain(2, 1, 32, Vec::new()) }.bytes()?;
    let masks = [0x00ff_0000_u32, 0xff00, 0xff, 0xff00_0000].map(u32::to_le_bytes);
    file.splice(10..18, [122_u32.to_le_bytes(), 108_u32.to_le_bytes()].concat());
    file.extend(masks.concat());
    file.extend([0; 52]);
    file.extend(rows);
    Ok(file)
}

#[test]
fn a_bitmap_that_says_how_much_shines_through_is_laid_on_white_unless_all_of_it_would_vanish() -> Tested<()> {
    let shining = picture("a.bmp", with_alpha(&[0, 0, 255, 255, 0, 0, 255, 0])?, 100)?;
    assert_eq!(shining.pixels, [RED, WHITE].concat());
    let vanished = picture("a.bmp", with_alpha(&[0, 0, 255, 0, 255, 0, 0, 0])?, 100)?;
    assert_eq!(vanished.pixels, [RED, BLUE].concat());
    Ok(())
}

#[test]
fn rows_run_upwards_unless_the_height_is_below_zero_and_end_on_four_bytes() -> Tested<()> {
    let rows = [0, 0, 255, 9, 255, 0, 0, 9];
    assert_eq!(drawn(&Bitmap::plain(1, 2, 24, rows.to_vec()))?, [BLUE, RED]);
    assert_eq!(drawn(&Bitmap::plain(1, -2, 24, rows.to_vec()))?, [RED, BLUE]);
    Ok(())
}

#[test]
fn a_bitmap_of_the_first_windows_is_read() -> Tested<()> {
    let mut file = b"BM\0\0\0\0\0\0\0\0\x20\0\0\0\x0c\0\0\0\x02\0\x01\0\x01\0\x01\0".to_vec();
    file.extend([0, 0, 255, 255, 0, 0, 0b0100_0000, 0, 0, 0]);
    assert_eq!(picture("a.bmp", file, 100)?.pixels, [RED, BLUE].concat());
    Ok(())
}

#[test]
fn runs_of_a_packed_bitmap_are_unpacked_and_what_they_skip_is_white() -> Tested<()> {
    let eight = |rows: &[u8]| Bitmap { packing: 1, ..listed(4, 2, 8, rows) };
    let lines = drawn(&eight(&[4, 2, 0, 0, 0, 3, 0, 1, 2, 0, 1, 3, 0, 1]))?;
    assert_eq!(lines, [RED, GREEN, BLUE, BLACK, BLUE, BLUE, BLUE, BLUE]);
    let skipped = drawn(&eight(&[1, 0, 0, 2, 1, 1, 9, 1, 0, 1]))?;
    assert_eq!(skipped, [WHITE, WHITE, GREEN, GREEN, RED, WHITE, WHITE, WHITE]);
    let four = Bitmap { packing: 2, ..listed(5, 1, 4, &[2, 0x01, 0, 3, 0x23, 0x10, 0, 1]) };
    assert_eq!(drawn(&four)?, [RED, GREEN, BLUE, BLACK, GREEN]);
    let whole = eight(&[4, 2, 0, 0, 4, 1]);
    assert_eq!(drawn(&whole)?, [GREEN, GREEN, GREEN, GREEN, BLUE, BLUE, BLUE, BLUE]);
    Ok(())
}

#[test]
fn a_bitmap_that_ends_early_is_not_drawn() -> Tested<()> {
    let short = Bitmap::plain(1, 2, 24, vec![0; 7]).bytes()?;
    assert_eq!(answers("a.bmp", short, &[1], 100)?, vec![undrawn(1, CUT)]);
    for rows in [&[4_u8, 2, 0, 0][..], &[4], &[0], &[0, 4, 1], &[0, 2, 1], &[]] {
        let packed = Bitmap { packing: 1, ..listed(4, 2, 8, rows) }.bytes()?;
        assert_eq!(answers("a.bmp", packed, &[1], 100)?, vec![undrawn(1, CUT)], "{rows:?}");
    }
    Ok(())
}

#[test]
fn a_bitmap_sift_cannot_read_is_refused_by_what_it_holds() -> Tested<()> {
    let holds = |what: &str| format!("holds {what}, which sift does not read: save it as PNG");
    let packed = |bits, packing| Bitmap { packing, ..Bitmap::plain(1, 1, bits, vec![0; 8]) };
    let named = [
        (packed(24, 4), "a bitmap of 24 bits a pixel with compression 4"),
        (packed(0, 5), "a bitmap of 0 bits a pixel with compression 5"),
        (packed(1, 3), "a bitmap of 1 bits a pixel with compression 3"),
        (packed(8, 2), "a bitmap of 8 bits a pixel with compression 2"),
        (packed(2, 0), "a bitmap of 2 bits a pixel with compression 0"),
        (packed(64, 0), "a bitmap of 64 bits a pixel with compression 0"),
    ];
    for (bitmap, what) in named {
        let told = seen("a.bmp", bitmap.bytes()?).err().map(|fault| fault.to_string());
        assert_eq!(told, Some(holds(what)));
    }
    let small = unhexed(&format!("424d{}14000000", "00".repeat(12)))?;
    let told = |bytes| seen("a.bmp", bytes).err().map(|fault| fault.to_string());
    assert_eq!(told(small), Some(holds("a bitmap with a header of 20 bytes")));
    assert_eq!(told(unhexed("424d00000000000000003600000010")?).as_deref(), Some("ends within its header"));
    Ok(())
}

use std::iter::repeat_n;
use std::path::Path;

use sift_convert::MEMORY_CAP;
use sift_proto::converting::{Message, Sent, Ticket};
use sift_proto::page::DrawnPage;
use sift_proto::stream::{receive, send};
use sift_start::spawn;

use crate::office::Tested;
use crate::pdf_kit::{undrawn, wanted};
use crate::picture_kit::{TOO_MUCH_PACKED, answers, picture, seen, unhexed, unseen, without_text};
use crate::picture_samples::{JPEG_TIFF, LOSSLESS_WEBP, WEBP};
use crate::tarred_kit::Runs;

const HEIGHT: u16 = 257;
const OFFSETS: u16 = 273;
const ROWS: u16 = 278;
const SIZES: u16 = 279;
const TABLES: u16 = 347;
const JPEG_AT: u32 = 8;
const JPEG_BYTES: u32 = 103;
const TABLE_BYTES: u32 = 289;
const DIRECTORY: usize = 112;
const LARGER_JPEG: &str = "cannot be decoded: its JPEG is larger than the part of the picture it fills";
const TWO_FRAMES: &str = "cannot be decoded: its JPEG has two frames";
const LARGER_FRAME: &str = "cannot be decoded: its frame is larger than the picture";
const VAST_FRAME: [u8; 9] = [0xff, 0xc0, 0, 17, 8, 0x40, 0, 0x40, 0];
const VAST_PARTS: [u8; 10] = [3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0];
const SCAN: [u8; 14] = [0xff, 0xda, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 0x3f, 0];

fn place(file: &[u8], tag: u16) -> Tested<usize> {
    let entries = file.get(DIRECTORY..).ok_or("a directory")?;
    let sought = entries
        .get(2..)
        .ok_or("entries")?
        .as_chunks::<12>()
        .0
        .iter()
        .position(|entry| entry.starts_with(&tag.to_le_bytes()));
    Ok(sought.ok_or("the entry")?.saturating_mul(12).saturating_add(DIRECTORY).saturating_add(2))
}

fn told(file: &mut [u8], tag: u16, value: u32) -> Tested<()> {
    let from = place(file, tag)?.saturating_add(8);
    file.get_mut(from..from.saturating_add(4)).ok_or("a value")?.copy_from_slice(&value.to_le_bytes());
    Ok(())
}

fn listed(file: &mut Vec<u8>, tag: u16, count: usize, values: &[u8]) -> Tested<()> {
    let from = place(file, tag)?.saturating_add(4);
    let count = u32::try_from(count)?;
    file.get_mut(from..from.saturating_add(4)).ok_or("a count")?.copy_from_slice(&count.to_le_bytes());
    let start = u32::try_from(file.len())?;
    told(file, tag, start)?;
    file.extend(values);
    Ok(())
}

fn strips(height: u32, rows: u32, count: usize, size: u32) -> Tested<Vec<u8>> {
    let mut file = unhexed(JPEG_TIFF)?;
    let words = |word: u32| repeat_n(word, count).flat_map(u32::to_le_bytes).collect::<Vec<u8>>();
    told(&mut file, HEIGHT, height)?;
    told(&mut file, ROWS, rows)?;
    if count == 1 {
        return Ok(file);
    }
    listed(&mut file, OFFSETS, count, &words(JPEG_AT))?;
    listed(&mut file, SIZES, count, &words(size))?;
    Ok(file)
}

fn tabled(put: &[u8]) -> Tested<Vec<u8>> {
    let mut file = unhexed(JPEG_TIFF)?;
    let own = file.get(256..).ok_or("tables")?;
    let tables = [own.get(..2).ok_or("a start")?, put, own.get(2..).ok_or("the rest")?].concat();
    listed(&mut file, TABLES, tables.len(), &tables)?;
    Ok(file)
}

fn moving(canvas: [u8; 2], sample: &str, more: &[u8]) -> Tested<Vec<u8>> {
    let frame = unhexed(sample)?.split_off(12);
    let [wide, high] = canvas;
    let head = [b"VP8X\x0a\0\0\0\0\0\0\0", [wide, 0, 0, high, 0, 0].as_slice()].concat();
    let body = [b"WEBP".to_vec(), head, more.to_vec(), frame].concat();
    Ok([b"RIFF".as_slice(), &u32::try_from(body.len())?.to_le_bytes(), &body].concat())
}

fn profiled(profile: &[u8]) -> Tested<Vec<u8>> {
    let mut file = Vec::new();
    let mut info = png::Info::with_size(2, 1);
    info.color_type = png::ColorType::Grayscale;
    let mut writer = png::Encoder::with_info(&mut file, info)?.write_header()?;
    writer.write_chunk(png::chunk::iCCP, &[b"icc\0\0".as_slice(), profile].concat())?;
    writer.write_image_data(&[0, 255])?;
    drop(writer);
    Ok(file)
}

fn zeros(count: u64) -> Vec<u8> {
    let packed = Runs::new().zeros(count).unverified();
    [b"\x78\x01", packed.get(10..).unwrap_or_default()].concat()
}

#[test]
fn a_strip_whose_jpeg_is_larger_than_the_strip_is_refused_and_a_last_one_that_fills_it_is_read() -> Tested<()> {
    let page = picture("a.tif", strips(20, 16, 2, JPEG_BYTES)?, 100)?;
    assert_eq!((page.width, page.height), (24, 20));
    for (height, rows, count) in [(100, 1, 100), (15, 15, 1), (30, 15, 2)] {
        let file = strips(height, rows, count, JPEG_BYTES)?;
        assert_eq!(seen("a.tif", file.clone())?, [without_text("", 1)], "{height}");
        assert_eq!(answers("a.tif", file, &[1], 100)?, [undrawn(1, LARGER_JPEG)], "{height}");
    }
    let mut narrow = strips(16, 16, 1, JPEG_BYTES)?;
    told(&mut narrow, 256, 23)?;
    assert_eq!(answers("a.tif", narrow, &[1], 100)?, [undrawn(1, LARGER_JPEG)]);
    Ok(())
}

#[test]
fn a_tiff_whose_strips_share_their_data_is_drawn_up_to_so_much_of_it() -> Tested<()> {
    let bounded = |count: u32| -> Tested<Vec<u8>> {
        let mut file = strips(count, 1, usize::try_from(count)?, (1 << 20) - TABLE_BYTES)?;
        file.resize(8 + (1 << 20), 0);
        Ok(file)
    };
    assert_eq!(answers("a.tif", bounded(384)?, &[1], 20)?, [undrawn(1, LARGER_JPEG)]);
    assert_eq!(answers("a.tif", bounded(385)?, &[1], 20)?, [undrawn(1, TOO_MUCH_PACKED)]);
    Ok(())
}

#[test]
fn the_tables_of_a_tiff_count_with_each_strip_that_shares_them() -> Tested<()> {
    let refusal = |bytes: usize| -> Tested<String> {
        let mut file = strips(1_024, 1, 1_024, JPEG_BYTES)?;
        listed(&mut file, TABLES, bytes, &vec![0; bytes])?;
        unseen("a.tif", file)
    };
    let shared = (384 << 10) - usize::try_from(JPEG_BYTES)?;
    assert_eq!(refusal(shared)?, "cannot be decoded: its JPEG has no frame");
    assert_eq!(refusal(shared.saturating_add(1))?, TOO_MUCH_PACKED);
    Ok(())
}

#[test]
fn the_tables_of_a_tiff_that_hold_a_frame_are_refused_before_it_is_unpacked() -> Tested<()> {
    assert_eq!(picture("a.tif", tabled(b"\xff\xfe\0\x04ok")?, 100)?, picture("a.tif", unhexed(JPEG_TIFF)?, 100)?);
    let frame = [VAST_FRAME.as_slice(), &VAST_PARTS].concat();
    let scanned = [frame.as_slice(), &SCAN].concat();
    let hidden = [b"\xff\xd0\0\x15".as_slice(), &frame].concat();
    assert_eq!(picture("a.tif", tabled(&hidden)?, 100)?, picture("a.tif", unhexed(JPEG_TIFF)?, 100)?);
    for (put, reason) in [(frame, TWO_FRAMES), (scanned, LARGER_JPEG)] {
        assert_eq!(answers("a.tif", tabled(&put)?, &[1], 100)?, [undrawn(1, reason)]);
    }
    Ok(())
}

#[test]
fn a_frame_larger_than_its_picture_is_refused_before_it_is_unpacked() -> Tested<()> {
    let part = |sample: &str| -> Tested<Vec<u8>> {
        let frame = unhexed(sample)?.split_off(12);
        let size = u32::try_from(frame.len().saturating_add(16))?;
        let shape = [0, 0, 0, 0, 0, 0, 23, 0, 0, 15, 0, 0, 0, 0, 0, 0];
        Ok([b"ANMF".as_slice(), &size.to_le_bytes(), &shape, &frame].concat())
    };
    for sample in [WEBP, LOSSLESS_WEBP] {
        assert_eq!(seen("a.webp", moving([23, 15], sample, &[])?)?, [without_text("", 1)]);
        for canvas in [[22, 15], [23, 14]] {
            assert_eq!(unseen("a.webp", moving(canvas, sample, &[])?)?, LARGER_FRAME, "{canvas:?}");
            assert_eq!(unseen("a.webp", moving(canvas, sample, &part(sample)?)?)?, LARGER_FRAME, "{canvas:?}");
        }
    }
    let odd = b"XMP \x03\0\0\0abc\0";
    assert_eq!(seen("a.webp", moving([23, 15], WEBP, odd)?)?, [without_text("", 1)]);
    assert_eq!(unseen("a.webp", moving([22, 15], WEBP, odd)?)?, LARGER_FRAME);
    Ok(())
}

#[test]
fn small_pictures_that_claim_much_never_cost_the_worker() -> Tested<()> {
    let frame = [VAST_FRAME.as_slice(), &VAST_PARTS, &SCAN].concat();
    let mut still = moving([0xef, 0xef], WEBP, &[])?;
    let size = still.len().saturating_sub(unhexed(WEBP)?.len()).saturating_add(26);
    still.get_mut(size..size.saturating_add(4)).ok_or("a size")?.copy_from_slice(&[0xff, 0x3f, 0xff, 0x3f]);
    still.get_mut(24..30).ok_or("a canvas")?.copy_from_slice(&[0xef, 0x22, 0, 0xef, 0x22, 0]);
    let files = [("a.tif", tabled(&frame)?), ("a.webp", still), ("a.png", profiled(&zeros(300 << 20))?)];
    let mut worker = spawn(Path::new(env!("CARGO_BIN_EXE_sift-convert")), &[], Some(MEMORY_CAP))?;
    let mut to = worker.stdin.take().ok_or("the way in")?;
    for (name, bytes) in files {
        let call = Ticket { id: 7, urgent: false, budget_ms: 0 };
        let wanted = wanted("", &[1], 100);
        send(&mut to, &Message::Draw { call, name: name.to_owned(), sent: Sent::Bytes(bytes), wanted })?;
    }
    send(&mut to, &Message::Bye)?;
    let mut from = worker.stdout.take().ok_or("the way out")?;
    assert_eq!(receive(&mut from)?, Some(undrawn(1, LARGER_JPEG)));
    assert_eq!(receive(&mut from)?, Some(undrawn(1, LARGER_FRAME)));
    let page = DrawnPage { number: 1, part: 0, width: 2, height: 1, pixels: vec![0, 0, 0, 255, 255, 255] };
    assert_eq!(receive(&mut from)?, Some(Message::Drawn { id: 7, page }));
    assert_eq!(receive::<Message>(&mut from)?, None);
    assert!(worker.wait()?.success());
    Ok(())
}

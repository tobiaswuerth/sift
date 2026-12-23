use crate::office::Tested;
use crate::pdf_kit::undrawn;
use crate::picture_kit::{
    Bitmap, TOO_LARGE, TiffPage, TiffTag, answers, gray_page, seen, tag, tiff_of, unhexed, without_text,
};
use crate::picture_samples::{GIF, JPEG, PROGRESSIVE_JPEG};

const WIDE: u32 = 40_000;

fn told(name: &str, bytes: Vec<u8>) -> Option<String> {
    seen(name, bytes).err().map(|fault| fault.to_string())
}

fn sized(sample: &str, frame: [u8; 2], width: u16, height: u16) -> Tested<Vec<u8>> {
    let mut bytes = unhexed(sample)?;
    let start = bytes.windows(3).position(|three| three == [frame[0], frame[1], 0]).ok_or("a frame")?;
    let sides = [height.to_be_bytes(), width.to_be_bytes()].concat();
    bytes.splice(start.saturating_add(5)..start.saturating_add(9), sides);
    Ok(bytes)
}

fn portable(width: u32, height: u32) -> Tested<Vec<u8>> {
    let mut file = Vec::new();
    drop(png::Encoder::new(&mut file, width, height).write_header()?);
    Ok(file)
}

fn passes(width: u32, height: u32) -> Tested<Vec<u8>> {
    let mut info = png::Info::with_size(width, height);
    info.interlaced = true;
    let mut file = Vec::new();
    drop(png::Encoder::with_info(&mut file, info)?.write_header()?);
    Ok(file)
}

fn canvas(width: u32, height: u32) -> Vec<u8> {
    let side = |side: u32| side.saturating_sub(1).to_le_bytes().into_iter().take(3);
    let head = b"RIFF\x1e\0\0\0WEBPVP8X\x0a\0\0\0\0\0\0\0".iter().copied();
    head.chain(side(width)).chain(side(height)).chain(b"VP8L\0\0\0\0".iter().copied()).collect()
}

#[test]
fn a_picture_of_a_billion_pixels_in_a_few_bytes_is_refused_before_it_is_unpacked() -> Tested<()> {
    let mut graphics = unhexed(GIF)?;
    graphics.splice(6..10, [0xff; 4]);
    let side = i32::try_from(WIDE)?;
    let vast = [
        ("a.png", portable(WIDE, WIDE)?),
        ("a.jpg", sized(JPEG, [0xff, 0xc0], 40_000, 40_000)?),
        ("a.gif", graphics),
        ("a.webp", canvas(WIDE, WIDE)),
        ("a.tif", tiff_of(&[TiffPage { strip: Vec::new(), ..gray_page(1, 1, tall())? }])?),
        ("a.bmp", Bitmap::plain(side, side, 1, Vec::new()).bytes()?),
    ];
    for (name, bytes) in vast {
        assert!(bytes.len() < 700, "{name}: {}", bytes.len());
        assert_eq!(told(name, bytes.clone()).as_deref(), Some(TOO_LARGE), "{name}");
        assert_eq!(answers(name, bytes, &[1], 100)?, vec![undrawn(1, TOO_LARGE)], "{name}");
    }
    Ok(())
}

fn tall() -> Vec<TiffTag> {
    vec![tag(256, &[WIDE]), tag(257, &[WIDE]), tag(278, &[WIDE])]
}

#[test]
fn a_picture_is_read_up_to_the_pixels_and_the_memory_it_may_take() -> Tested<()> {
    let one = || Ok(vec![without_text("", 1)]);
    let shown = |read: Tested<_>| read.map_err(|fault| fault.to_string());
    let refused = || Err(TOO_LARGE.to_owned());
    let cases = [
        ("a.png", portable(1 << 20, 512)?, one()),
        ("a.png", portable(1 << 20, 513)?, refused()),
        ("a.png", portable((1 << 20) + 1, 1)?, refused()),
        ("a.png", portable(1, (1 << 20) + 1)?, refused()),
        ("a.png", passes(10_240, 9_830)?, one()),
        ("a.png", passes(10_240, 9_831)?, refused()),
        ("a.jpg", sized(JPEG, [0xff, 0xc0], 16_384, 8_192)?, one()),
        ("a.jpg", sized(JPEG, [0xff, 0xc0], 16_384, 8_193)?, refused()),
        ("a.jpg", sized(PROGRESSIVE_JPEG, [0xff, 0xc2], 8_192, 5_461)?, one()),
        ("a.jpg", sized(PROGRESSIVE_JPEG, [0xff, 0xc2], 8_192, 5_462)?, refused()),
    ];
    for (name, bytes, expected) in cases {
        assert_eq!(shown(seen(name, bytes)), expected, "{name}");
    }
    Ok(())
}

#[test]
fn a_jpeg_sift_cannot_read_is_refused_by_what_it_holds() -> Tested<()> {
    let sound = unhexed(JPEG)?;
    let frame = sound.windows(2).position(|pair| pair == [0xff, 0xc0]).ok_or("a frame")?;
    let with = |place: usize, byte: u8| -> Tested<Option<String>> {
        let mut bytes = sound.clone();
        *bytes.get_mut(frame.saturating_add(place)).ok_or("a place")? = byte;
        Ok(told("a.jpg", bytes))
    };
    let holds = |what: &str| Some(format!("holds {what}, which sift does not read: save it as PNG"));
    assert_eq!(with(1, 0xc3)?, holds("a JPEG packed without loss"));
    assert_eq!(with(1, 0xc5)?, holds("a JPEG in layers"));
    assert_eq!(with(1, 0xc9)?, holds("a JPEG packed by arithmetic coding"));
    assert_eq!(with(4, 12)?, holds("samples of 12 bits"));
    let without = b"\xff\xd8\xff\xc0\0\x07\x08\0\x01\0\x01\xff\xda\0\x03\x01".to_vec();
    assert_eq!(told("a.jpg", without).as_deref(), Some("cannot be decoded: its JPEG has no frame"));
    Ok(())
}

#[test]
fn a_picture_without_a_pixel_is_refused() -> Tested<()> {
    let empty = "is less than one pixel wide or high";
    let mut graphics = unhexed(GIF)?;
    graphics.splice(6..8, [0; 2]);
    assert_eq!(told("a.gif", graphics).as_deref(), Some(empty));
    assert_eq!(told("a.bmp", Bitmap::plain(0, 4, 24, Vec::new()).bytes()?).as_deref(), Some(empty));
    assert_eq!(told("a.bmp", Bitmap::plain(-4, 4, 24, Vec::new()).bytes()?).as_deref(), Some(empty));
    assert_eq!(told("a.jpg", sized(JPEG, [0xff, 0xc0], 24, 0)?).as_deref(), Some(empty));
    Ok(())
}

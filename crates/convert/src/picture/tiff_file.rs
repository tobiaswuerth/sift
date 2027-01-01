use std::borrow::Cow;
use std::ops::ControlFlow;

use sift_core::num::{at, far, wide};
use sift_core::page::PageView;
use sift_proto::page::{DrawnPage, PagesWanted};
use tiff::decoder::ifd::Value;
use tiff::decoder::{ChunkType, Decoder, DecodingBuffer, Limits};
use tiff::tags::Tag;

use crate::drawing::GivePage;
use crate::fault::{ConvertFault, guarded};
use crate::picture::canvas::Canvas;
use crate::picture::ink::Ink;
use crate::picture::jpeg_file::check_header;
use crate::picture::jpeg_frame::JpegFrame;
use crate::picture::refusal::{no_page, undecoded, unsupported};
use crate::picture::signs::signs;
use crate::picture::size::{MOST_DECODED, PictureSize, check_memory, check_passes};
use crate::picture::tiff_source::TiffSource;
use crate::picture::tiff_weight::Directories;
use crate::picture::turning::upright;

const COPY_OR_MASK: u64 = 0b101;
const UNPACKED: u64 = 1;
const JPEG: u64 = 7;
const SEPARATE: u64 = 2;
const PALETTE: u64 = 3;
const FROM_THE_RIGHT: u64 = 2;
const ALPHAS: [u64; 2] = [1, 2];
const WHOLE_NUMBERS: [u64; 2] = [1, 4];
const BYTE_BITS: u32 = 8;
const MARK_BYTES: usize = 2;
const TOO_MUCH_PACKED: &str = "holds more packed data than is unpacked at once: save it anew";
const LARGER_JPEG: &str = "its JPEG is larger than the part of the picture it fills";

struct KnownInk {
    light: u64,
    ink: Ink,
    without_alpha: Ink,
}

const INKS: [KnownInk; 7] = [
    KnownInk { light: 0, ink: Ink::Gray, without_alpha: Ink::Gray },
    KnownInk { light: 1, ink: Ink::Gray, without_alpha: Ink::Gray },
    KnownInk { light: 1, ink: Ink::GrayAlpha, without_alpha: Ink::GrayBeside },
    KnownInk { light: 2, ink: Ink::Colour, without_alpha: Ink::Colour },
    KnownInk { light: 2, ink: Ink::ColourAlpha, without_alpha: Ink::Colour },
    KnownInk { light: 5, ink: Ink::Print, without_alpha: Ink::Print },
    KnownInk { light: 6, ink: Ink::Video, without_alpha: Ink::Video },
];

type TiffDecoder<'a> = Decoder<TiffSource<'a>>;

struct OpenedPage<'a> {
    page: TiffPage,
    decoder: TiffDecoder<'a>,
}

struct TiffPage {
    size: PictureSize,
    ink: Ink,
    bits: u32,
    jpeg: bool,
}

fn opened_at(bytes: &[u8], head: Vec<u8>) -> Result<TiffDecoder<'_>, ConvertFault> {
    let mut limits = Limits::default();
    limits.decoding_buffer_size = far(MOST_DECODED);
    guarded(|| Ok(Decoder::new(TiffSource::headed(bytes, head)).map_err(undecoded)?.with_limits(limits)))
}

pub(crate) fn sized(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    let directories = Directories::of(bytes);
    let first = directories.weigh()?.into_iter().next().unwrap_or(0);
    OpenedPage::of(opened_at(bytes, directories.head(first))?).map(|opened| opened.page.size)
}

pub(crate) fn pages(bytes: &[u8]) -> Result<Vec<Result<(), ConvertFault>>, ConvertFault> {
    let mut pages = Vec::new();
    walk(bytes, |_, page| {
        pages.push(page.map(drop));
        ControlFlow::Continue(())
    })?;
    Ok(pages)
}

pub(crate) fn draw(bytes: &[u8], wanted: &PagesWanted, give: &mut GivePage<'_>) -> Result<(), ConvertFault> {
    let mut asked = wanted.pages.iter().copied().peekable();
    let mut told = ControlFlow::Continue(());
    walk(bytes, |number, page| {
        if let Some(view) = asked.next_if_eq(&PageView::whole(number)) {
            told = give(&view, page.and_then(|mut page| guarded(|| page.drawn(bytes, wanted.longest))));
        }
        if asked.peek().is_none() { ControlFlow::Break(()) } else { told }
    })?;
    for view in asked {
        if told.is_continue() {
            told = give(&view, Err(no_page()));
        }
    }
    Ok(())
}

fn walk<'a>(
    bytes: &'a [u8],
    mut visit: impl FnMut(u32, Result<OpenedPage<'a>, ConvertFault>) -> ControlFlow<()>,
) -> Result<(), ConvertFault> {
    let directories = Directories::of(bytes);
    let mut starts = directories.weigh()?.into_iter();
    let first = opened_at(bytes, directories.head(starts.next().unwrap_or(0)));
    let mut number = 1;
    let mut stopped = visit(number, first.and_then(OpenedPage::of));
    while stopped.is_continue()
        && let Some(start) = starts.next()
    {
        let mut opened = opened_at(bytes, directories.head(start));
        if !opened.as_mut().is_ok_and(is_copy) {
            number = number.saturating_add(1);
            stopped = visit(number, opened.and_then(OpenedPage::of));
        }
    }
    Ok(())
}

fn is_copy(decoder: &mut TiffDecoder<'_>) -> bool {
    told(decoder, Tag::NewSubfileType, 0).is_ok_and(|kind| kind & COPY_OR_MASK != 0)
}

fn told(decoder: &mut TiffDecoder<'_>, tag: Tag, unsaid: u64) -> Result<u64, ConvertFault> {
    Ok(listed(decoder, tag)?.first().copied().unwrap_or(unsaid))
}

fn listed(decoder: &mut TiffDecoder<'_>, tag: Tag) -> Result<Vec<u64>, ConvertFault> {
    Ok(decoder.find_tag_unsigned_vec(tag).map_err(undecoded)?.unwrap_or_default())
}

impl<'a> OpenedPage<'a> {
    fn of(mut decoder: TiffDecoder<'a>) -> Result<Self, ConvertFault> {
        Ok(Self { page: TiffPage::of(&mut decoder)?, decoder })
    }

    fn drawn(&mut self, bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
        self.page.drawn(&mut self.decoder, bytes, longest)
    }
}

impl TiffPage {
    fn of(decoder: &mut TiffDecoder<'_>) -> Result<Self, ConvertFault> {
        let (width, height) = decoder.dimensions().map_err(undecoded)?;
        let size = PictureSize::of(width, height)?;
        check_tiles(decoder, size)?;
        let packing = told(decoder, Tag::Compression, UNPACKED)?;
        match packing {
            UNPACKED | JPEG | 4 | 5 | 8 | 32_773 | 32_946 => {}
            2 | 3 => return Err(unsupported("a picture packed for the Group 3 fax")),
            6 => return Err(unsupported("a JPEG stored in the old way")),
            other => return Err(unsupported(format!("a picture packed by method {other}"))),
        }
        if packing != JPEG && told(decoder, Tag::FillOrder, 1)? == FROM_THE_RIGHT {
            return Err(unsupported("bits that run from right to left"));
        }
        let ink = ink(decoder)?;
        let bits = told(decoder, Tag::BitsPerSample, 1)?;
        if !(matches!(bits, 8 | 16) || ink == Ink::Gray && matches!(bits, 1 | 2 | 4)) {
            return Err(unsupported(format!("samples of {bits} bits")));
        }
        let shades = size.pixels().saturating_mul(wide(ink.samples()));
        check_memory(shades.saturating_mul(bits).div_ceil(u64::from(BYTE_BITS)))?;
        Ok(Self { size, ink, bits: u32::try_from(bits).unwrap_or(0), jpeg: packing == JPEG })
    }

    fn drawn(&self, decoder: &mut TiffDecoder<'_>, bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
        let mut canvas = Canvas::new(self.size, longest, self.ink)?;
        let parts = parts(decoder, bytes)?;
        let tables = if self.jpeg { tables(decoder)? } else { Vec::new() };
        let packed = parts.iter().map(|part| wide(part.len().saturating_add(tables.len())));
        if packed.fold(0, u64::saturating_add) > MOST_DECODED {
            return Err(ConvertFault::Refused(TOO_MUCH_PACKED.to_owned()));
        }
        if self.jpeg {
            self.weigh_jpegs(decoder, &tables, &parts)?;
        }
        let reflections = upright(told(decoder, Tag::Orientation, 1)?);
        let mut shades = decoder.read_image().map_err(undecoded)?;
        if let DecodingBuffer::U16(deep) = shades.as_buffer(0) {
            for row in deep.chunks_exact(self.size.line().saturating_mul(self.ink.samples()).max(1)) {
                canvas.lay(&row.iter().map(|shade| shade.to_be_bytes()[0]).collect::<Vec<u8>>());
            }
        } else if self.bits == BYTE_BITS {
            canvas.lay_all(shades.as_buffer(0).as_bytes(), self.size);
        } else {
            self.lay_signs(shades.as_buffer(0).as_bytes(), &mut canvas);
        }
        canvas.finish(reflections)
    }

    fn lay_signs(&self, packed: &[u8], canvas: &mut Canvas) {
        let held = at(BYTE_BITS.checked_div(self.bits).unwrap_or(1));
        let step = u8::MAX.checked_div(u8::MAX.unbounded_shr(BYTE_BITS.saturating_sub(self.bits))).unwrap_or(0);
        for row in packed.chunks_exact(self.size.line().div_ceil(held).max(1)) {
            let shades = signs(row, self.bits).take(self.size.line()).map(|sign| sign.saturating_mul(step));
            canvas.lay(&shades.collect::<Vec<u8>>());
        }
    }

    fn weigh_jpegs(&self, decoder: &TiffDecoder<'_>, tables: &[u8], parts: &[&[u8]]) -> Result<(), ConvertFault> {
        let (width, height) = decoder.chunk_dimensions();
        let mut passed = 0_u64;
        for part in parts {
            let jpeg = joined(tables, part);
            let frame = JpegFrame::of(&jpeg)?;
            if frame.size.width > width || frame.size.height > height {
                return Err(undecoded(LARGER_JPEG));
            }
            let whole = self.size.pixels().saturating_mul(wide(self.ink.samples()));
            let unpacked = frame.bytes_of_a_pixel(u64::from(frame.parts));
            check_memory(frame.size.pixels().saturating_mul(unpacked).saturating_add(whole))?;
            passed = passed.saturating_add(frame.pixels_passed());
            check_passes(passed)?;
            check_header(&jpeg, frame.size)?;
        }
        Ok(())
    }
}

fn tables(decoder: &mut TiffDecoder<'_>) -> Result<Vec<u8>, ConvertFault> {
    let held = decoder.find_tag(Tag::JPEGTables).and_then(|held| held.map(Value::into_u8_vec).transpose());
    Ok(held.map_err(undecoded)?.unwrap_or_default())
}

fn joined<'a>(tables: &[u8], part: &'a [u8]) -> Cow<'a, [u8]> {
    let Some((tables, _)) = tables.split_last_chunk::<MARK_BYTES>() else { return Cow::Borrowed(part) };
    Cow::Owned([tables, part.get(MARK_BYTES..).unwrap_or_default()].concat())
}

fn parts<'a>(decoder: &mut TiffDecoder<'_>, bytes: &'a [u8]) -> Result<Vec<&'a [u8]>, ConvertFault> {
    let [starts, lengths] = match decoder.get_chunk_type() {
        ChunkType::Strip => [Tag::StripOffsets, Tag::StripByteCounts],
        ChunkType::Tile => [Tag::TileOffsets, Tag::TileByteCounts],
    };
    let (starts, lengths) = (listed(decoder, starts)?, listed(decoder, lengths)?);
    let held = |start: &u64, length: u64| {
        let rest = bytes.get(far(*start)..).unwrap_or_default();
        rest.get(..far(length)).unwrap_or(rest)
    };
    Ok(starts.iter().zip(lengths).map(|(start, length)| held(start, length)).collect())
}

fn check_tiles(decoder: &TiffDecoder<'_>, size: PictureSize) -> Result<(), ConvertFault> {
    if decoder.get_chunk_type() == ChunkType::Strip {
        return Ok(());
    }
    let (width, height) = decoder.chunk_dimensions();
    let filled = |side: u32, tile: u32| side.checked_next_multiple_of(tile).unwrap_or(u32::MAX);
    PictureSize::of(filled(size.width, width), filled(size.height, height)).map(drop)
}

fn ink(decoder: &mut TiffDecoder<'_>) -> Result<Ink, ConvertFault> {
    let samples = told(decoder, Tag::SamplesPerPixel, 1)?;
    if samples > 1 && told(decoder, Tag::PlanarConfiguration, 1)? == SEPARATE {
        return Err(unsupported("colours apart from each other"));
    }
    if !WHOLE_NUMBERS.contains(&told(decoder, Tag::SampleFormat, 1)?) {
        return Err(unsupported("samples that are no whole numbers"));
    }
    let light = told(decoder, Tag::PhotometricInterpretation, 0)?;
    let mut known = INKS.iter().filter(|known| known.light == light).peekable();
    let known = match (light, known.peek()) {
        (PALETTE, _) => return Err(unsupported("a palette")),
        (_, None) => return Err(unsupported(format!("colours of kind {light}"))),
        (_, Some(_)) => known.find(|known| known.ink.samples() == far(samples)),
    };
    let known = known.ok_or_else(|| unsupported(format!("{samples} samples a pixel")))?;
    let unknown = listed(decoder, Tag::ExtraSamples)?.first().is_some_and(|kind| !ALPHAS.contains(kind));
    Ok(if unknown { known.without_alpha } else { known.ink })
}

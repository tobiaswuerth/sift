use std::io::Cursor;
use std::ops::ControlFlow;

use sift_core::num::{at, far, wide};
use sift_proto::page::{DrawnPage, MOST_PAGES, PagesWanted};
use tiff::decoder::{Decoder, DecodingBuffer, Limits};
use tiff::tags::Tag;

use crate::drawing::GivePage;
use crate::fault::{ConvertFault, guarded};
use crate::pages::TOO_MANY_PAGES;
use crate::picture::canvas::Canvas;
use crate::picture::ink::Ink;
use crate::picture::jpeg_frame::JpegFrame;
use crate::picture::refusal::{cut, no_page, undecoded, unsupported};
use crate::picture::signs::signs;
use crate::picture::size::{MOST_DECODED, PictureSize, check_memory};
use crate::picture::turning::upright;

const COPY_OR_MASK: u64 = 0b101;
const UNPACKED: u64 = 1;
const JPEG: u64 = 7;
const SEPARATE: u64 = 2;
const PALETTE: u64 = 3;
const WHOLE_NUMBERS: [u64; 2] = [1, 4];
const BYTE_BITS: u32 = 8;

struct KnownInk {
    light: u64,
    ink: Ink,
}

const INKS: [KnownInk; 7] = [
    KnownInk { light: 0, ink: Ink::Gray },
    KnownInk { light: 1, ink: Ink::Gray },
    KnownInk { light: 1, ink: Ink::GrayAlpha },
    KnownInk { light: 2, ink: Ink::Colour },
    KnownInk { light: 2, ink: Ink::ColourAlpha },
    KnownInk { light: 5, ink: Ink::Print },
    KnownInk { light: 6, ink: Ink::Video },
];

type TiffDecoder<'a> = Decoder<Cursor<&'a [u8]>>;

struct TiffPage {
    size: PictureSize,
    ink: Ink,
    bits: u32,
    jpeg: bool,
}

fn opened(bytes: &[u8]) -> Result<TiffDecoder<'_>, ConvertFault> {
    let mut limits = Limits::default();
    limits.decoding_buffer_size = far(MOST_DECODED);
    Ok(Decoder::new(Cursor::new(bytes)).map_err(undecoded)?.with_limits(limits))
}

pub(crate) fn sized(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    TiffPage::of(&mut opened(bytes)?).map(|page| page.size)
}

pub(crate) fn pages(bytes: &[u8]) -> Result<Vec<Result<(), ConvertFault>>, ConvertFault> {
    let mut pages = Vec::new();
    walk(bytes, |_, page, _| {
        pages.push(page.map(drop));
        ControlFlow::Continue(())
    })?;
    Ok(pages)
}

pub(crate) fn draw(bytes: &[u8], wanted: &PagesWanted, give: &mut GivePage<'_>) -> Result<(), ConvertFault> {
    let mut asked = wanted.pages.iter().copied().peekable();
    let mut told = ControlFlow::Continue(());
    walk(bytes, |number, page, decoder| {
        if asked.next_if_eq(&number).is_some() {
            let drawn = page.and_then(|page| guarded(|| page.drawn(decoder, bytes, wanted.longest)));
            told = give(number, drawn.map(|drawn| DrawnPage { number, ..drawn }));
        }
        if asked.peek().is_none() { ControlFlow::Break(()) } else { told }
    })?;
    for number in asked {
        if told.is_continue() {
            told = give(number, Err(no_page()));
        }
    }
    Ok(())
}

fn walk<'a>(
    bytes: &'a [u8],
    mut visit: impl FnMut(u32, Result<TiffPage, ConvertFault>, &mut TiffDecoder<'a>) -> ControlFlow<()>,
) -> Result<(), ConvertFault> {
    let mut decoder = opened(bytes)?;
    let mut number = 1;
    let mut stopped = visit(number, TiffPage::of(&mut decoder), &mut decoder);
    while stopped.is_continue() && decoder.more_images() {
        let page = match decoder.next_image().map_err(undecoded).and_then(|()| is_copy(&mut decoder)) {
            Ok(true) => continue,
            Ok(false) => TiffPage::of(&mut decoder),
            Err(fault) => Err(fault),
        };
        number = number.saturating_add(1);
        if number > MOST_PAGES {
            return Err(ConvertFault::Refused(TOO_MANY_PAGES.to_owned()));
        }
        stopped = visit(number, page, &mut decoder);
    }
    Ok(())
}

fn is_copy(decoder: &mut TiffDecoder<'_>) -> Result<bool, ConvertFault> {
    Ok(told(decoder, Tag::NewSubfileType, 0)? & COPY_OR_MASK != 0)
}

fn told(decoder: &mut TiffDecoder<'_>, tag: Tag, unsaid: u64) -> Result<u64, ConvertFault> {
    Ok(listed(decoder, tag)?.first().copied().unwrap_or(unsaid))
}

fn listed(decoder: &mut TiffDecoder<'_>, tag: Tag) -> Result<Vec<u64>, ConvertFault> {
    Ok(decoder.find_tag_unsigned_vec(tag).map_err(undecoded)?.unwrap_or_default())
}

impl TiffPage {
    fn of(decoder: &mut TiffDecoder<'_>) -> Result<Self, ConvertFault> {
        let (width, height) = decoder.dimensions().map_err(undecoded)?;
        let size = PictureSize::of(width, height)?;
        PictureSize::of(decoder.chunk_dimensions().0, 1)?;
        let packing = told(decoder, Tag::Compression, UNPACKED)?;
        match packing {
            UNPACKED | JPEG | 4 | 5 | 8 | 32_773 | 32_946 => {}
            2 | 3 => return Err(unsupported("a picture packed for the Group 3 fax")),
            6 => return Err(unsupported("a JPEG stored in the old way")),
            other => return Err(unsupported(format!("a picture packed by method {other}"))),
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
        if self.jpeg {
            self.weigh_jpegs(decoder, bytes)?;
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

    fn weigh_jpegs(&self, decoder: &mut TiffDecoder<'_>, bytes: &[u8]) -> Result<(), ConvertFault> {
        let mut starts = listed(decoder, Tag::StripOffsets)?;
        starts.extend(listed(decoder, Tag::TileOffsets)?);
        for start in starts {
            let frame = JpegFrame::of(bytes.get(far(start)..).ok_or_else(cut)?)?;
            let whole = self.size.pixels().saturating_mul(3);
            check_memory(frame.size.pixels().saturating_mul(frame.bytes_of_a_pixel()).saturating_add(whole))?;
        }
        Ok(())
    }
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
    match (light, known.peek()) {
        (PALETTE, _) => Err(unsupported("a palette")),
        (_, None) => Err(unsupported(format!("colours of kind {light}"))),
        (_, Some(_)) => known
            .find(|known| known.ink.samples() == far(samples))
            .map(|known| known.ink)
            .ok_or_else(|| unsupported(format!("{samples} samples a pixel"))),
    }
}

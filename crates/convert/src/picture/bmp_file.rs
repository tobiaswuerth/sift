use sift_core::num::{at, far};
use sift_proto::page::DrawnPage;

use crate::fault::ConvertFault;
use crate::picture::bmp_head::{BitmapHead, StoredRows};
use crate::picture::bmp_runs::BitmapRuns;
use crate::picture::canvas::Canvas;
use crate::picture::ink::{COLOURS, Ink};
use crate::picture::signs::signs;
use crate::picture::size::PictureSize;

const ROW_BITS: u64 = 32;
const ROW_BYTES: u64 = 4;
const BLACK: [u8; COLOURS] = [0; COLOURS];

pub(crate) fn sized(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    Ok(BitmapHead::of(bytes)?.size)
}

pub(crate) fn drawn(bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
    let head = BitmapHead::of(bytes)?;
    let ink = if matches!(head.stored, StoredRows::Masks { .. }) { Ink::ColourAlpha } else { Ink::Colour };
    let mut canvas = Canvas::new(head.size, longest, ink)?;
    let colour = |sign: u8| head.palette.get(usize::from(sign)).copied().unwrap_or(BLACK);
    match head.stored {
        StoredRows::Signs(bits) => {
            for row in rows(&head, bits) {
                canvas.lay(&signs(row, bits).take(head.size.line()).flat_map(colour).collect::<Vec<u8>>());
            }
        }
        StoredRows::Runs(bits) => BitmapRuns::new(head.rows, bits, head.size).lay(&mut canvas, colour),
        StoredRows::Colours => {
            for row in rows(&head, 24) {
                let pixels = row.as_chunks::<3>().0.iter().take(head.size.line());
                canvas.lay(&pixels.flat_map(|[blue, green, red]| [*red, *green, *blue]).collect::<Vec<u8>>());
            }
        }
        StoredRows::Masks { width, masks } => lay_shades(&head, width, masks, &mut canvas),
    }
    canvas.finish(head.reflections)
}

fn rows<'a>(head: &BitmapHead<'a>, bits: u32) -> impl Iterator<Item = &'a [u8]> {
    let line = u64::from(head.size.width).saturating_mul(u64::from(bits)).div_ceil(ROW_BITS).saturating_mul(ROW_BYTES);
    head.rows.chunks_exact(far(line).max(1)).take(at(head.size.height))
}

fn lay_shades(head: &BitmapHead<'_>, width: usize, masks: [u32; 4], canvas: &mut Canvas) {
    let bits = if width == 2 { 16 } else { 32 };
    let line = head.size.line();
    let pixels = |row: &[u8]| -> Vec<u32> {
        let pixel = |held: &[u8]| held.iter().rev().fold(0_u32, |pixel, byte| pixel << 8 | u32::from(*byte));
        row.chunks_exact(width).take(line).map(pixel).collect()
    };
    let [red, green, blue, alpha] = masks;
    let shines = alpha != 0 && rows(head, bits).any(|row| pixels(row).iter().any(|pixel| pixel & alpha != 0));
    for row in rows(head, bits) {
        let shades = pixels(row).into_iter().flat_map(|pixel| {
            let clear = if shines { shade(pixel, alpha) } else { u8::MAX };
            [shade(pixel, red), shade(pixel, green), shade(pixel, blue), clear]
        });
        canvas.lay(&shades.collect::<Vec<u8>>());
    }
}

fn shade(pixel: u32, mask: u32) -> u8 {
    let place = mask.trailing_zeros();
    let (held, most) = ((pixel & mask).unbounded_shr(place), mask.unbounded_shr(place));
    let scaled = u64::from(held).saturating_mul(u64::from(u8::MAX)).checked_div(u64::from(most)).unwrap_or(0);
    u8::try_from(scaled).unwrap_or(u8::MAX)
}

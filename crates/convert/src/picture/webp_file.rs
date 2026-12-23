use std::io::Cursor;

use image_webp::WebPDecoder;
use sift_core::num::far;
use sift_proto::page::DrawnPage;

use crate::fault::ConvertFault;
use crate::picture::canvas::Canvas;
use crate::picture::ink::Ink;
use crate::picture::refusal::{cut, undecoded};
use crate::picture::size::{MOST_DECODED, PictureSize};
use crate::picture::turning::recorded;
use crate::picture::webp_frame::check_frames;

const BYTES_OF_A_PHOTOGRAPH: u64 = 5;
const BYTES_OF_ANY_OTHER: u64 = 12;

fn opened(bytes: &[u8]) -> Result<WebPDecoder<Cursor<&[u8]>>, ConvertFault> {
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(undecoded)?;
    decoder.set_memory_limit(far(MOST_DECODED));
    Ok(decoder)
}

fn held(decoder: &mut WebPDecoder<Cursor<&[u8]>>, bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    let (width, height) = decoder.dimensions();
    let size = PictureSize::of(width, height)?;
    check_frames(bytes, size)?;
    let photograph = decoder.is_lossy() && !decoder.has_alpha() && !decoder.is_animated();
    size.within(if photograph { BYTES_OF_A_PHOTOGRAPH } else { BYTES_OF_ANY_OTHER })
}

pub(crate) fn sized(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    held(&mut opened(bytes)?, bytes)
}

pub(crate) fn drawn(bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
    let mut decoder = opened(bytes)?;
    let size = held(&mut decoder, bytes)?;
    let mut canvas = Canvas::new(size, longest, if decoder.has_alpha() { Ink::ColourAlpha } else { Ink::Colour })?;
    let mut pixels = vec![0; decoder.output_buffer_size().ok_or_else(cut)?];
    decoder.read_image(&mut pixels).map_err(undecoded)?;
    canvas.lay_all(&pixels, size);
    canvas.finish(recorded(decoder.exif_metadata().map_err(undecoded)?.as_deref()))
}

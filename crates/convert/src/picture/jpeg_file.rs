use sift_core::num::{at, wide};
use sift_proto::page::DrawnPage;
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

use crate::fault::ConvertFault;
use crate::picture::canvas::Canvas;
use crate::picture::ink::Ink;
use crate::picture::jpeg_frame::JpegFrame;
use crate::picture::refusal::undecoded;
use crate::picture::size::{PictureSize, check_passes};

pub(crate) fn sized(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    weighed(bytes).map(|frame| frame.size)
}

fn weighed(bytes: &[u8]) -> Result<JpegFrame, ConvertFault> {
    let frame = JpegFrame::of(bytes)?;
    frame.size.within(frame.bytes_of_a_pixel(wide(frame.ink().samples())))?;
    check_passes(frame.pixels_passed())?;
    Ok(frame)
}

fn bounded(size: PictureSize) -> DecoderOptions {
    DecoderOptions::default().set_max_width(size.line()).set_max_height(at(size.height))
}

pub(crate) fn check_header(bytes: &[u8], size: PictureSize) -> Result<(), ConvertFault> {
    JpegDecoder::new_with_options(ZCursor::new(bytes), bounded(size)).decode_headers().map_err(undecoded)
}

pub(crate) fn drawn(bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
    let frame = weighed(bytes)?;
    let size = frame.size;
    let ink = frame.ink();
    let colours = if ink == Ink::Gray { ColorSpace::Luma } else { ColorSpace::RGB };
    let mut canvas = Canvas::new(size, longest, ink)?;
    let options = bounded(size).jpeg_set_out_colorspace(colours);
    let pixels = JpegDecoder::new_with_options(ZCursor::new(bytes), options).decode().map_err(undecoded)?;
    canvas.lay_all(&pixels, size);
    canvas.finish(frame.reflections)
}

use std::io::Cursor;

use png::{ColorType, Decoder, Info, Limits, Transformations};
use sift_core::num::far;
use sift_proto::page::DrawnPage;

use crate::fault::ConvertFault;
use crate::picture::canvas::Canvas;
use crate::picture::ink::Ink;
use crate::picture::refusal::{cut, undecoded};
use crate::picture::size::{MOST_DECODED, PictureSize};
use crate::picture::turning::recorded;

const BYTES_IN_PASSES: u64 = 4;
const BYTES_IN_ROWS: u64 = 0;

fn opened(bytes: &[u8]) -> Decoder<Cursor<&[u8]>> {
    let mut decoder = Decoder::new_with_limits(Cursor::new(bytes), Limits { bytes: far(MOST_DECODED) });
    decoder.set_transformations(Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder
}

fn held(info: &Info<'_>) -> Result<PictureSize, ConvertFault> {
    let memory = if info.interlaced { BYTES_IN_PASSES } else { BYTES_IN_ROWS };
    PictureSize::of(info.width, info.height)?.within(memory)
}

pub(crate) fn sized(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    held(opened(bytes).read_header_info().map_err(undecoded)?)
}

pub(crate) fn drawn(bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
    let size = sized(bytes)?;
    let mut reader = opened(bytes).read_info().map_err(undecoded)?;
    let ink = match reader.output_color_type().0 {
        ColorType::Grayscale => Ink::Gray,
        ColorType::GrayscaleAlpha => Ink::GrayAlpha,
        ColorType::Rgb | ColorType::Indexed => Ink::Colour,
        ColorType::Rgba => Ink::ColourAlpha,
    };
    let mut canvas = Canvas::new(size, longest, ink)?;
    if reader.info().interlaced {
        let mut pixels = vec![0; reader.output_buffer_size().ok_or_else(cut)?];
        reader.next_frame(&mut pixels).map_err(undecoded)?;
        canvas.lay_all(&pixels, size);
    } else {
        while let Some(row) = reader.next_row().map_err(undecoded)? {
            canvas.lay(row.data());
        }
    }
    canvas.finish(recorded(reader.info().exif_metadata.as_deref()))
}

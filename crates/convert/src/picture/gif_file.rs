use std::io::Cursor;
use std::num::NonZeroU64;

use gif::{ColorOutput, DecodeOptions, Decoder, MemoryLimit};
use sift_proto::page::DrawnPage;

use crate::fault::ConvertFault;
use crate::picture::canvas::Canvas;
use crate::picture::ink::{COLOURS, Ink, WHITE};
use crate::picture::refusal::{cut, undecoded};
use crate::picture::size::{MOST_DECODED, PictureSize};

fn opened(bytes: &[u8]) -> Result<Decoder<Cursor<&[u8]>>, ConvertFault> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::Indexed);
    options.set_memory_limit(NonZeroU64::new(MOST_DECODED).map_or(MemoryLimit::Unlimited, MemoryLimit::Bytes));
    options.read_info(Cursor::new(bytes)).map_err(undecoded)
}

fn held(decoder: &Decoder<Cursor<&[u8]>>) -> Result<PictureSize, ConvertFault> {
    PictureSize::of(u32::from(decoder.width()), u32::from(decoder.height()))
}

pub(crate) fn sized(bytes: &[u8]) -> Result<PictureSize, ConvertFault> {
    held(&opened(bytes)?)
}

pub(crate) fn drawn(bytes: &[u8], longest: u16) -> Result<DrawnPage, ConvertFault> {
    let mut decoder = opened(bytes)?;
    let size = held(&decoder)?;
    let mut canvas = Canvas::new(size, longest, Ink::Colour)?;
    if decoder.read_next_frame().map_err(undecoded)?.is_none() {
        return Err(cut());
    }
    let frame = decoder.current_frame_info().ok_or_else(cut)?;
    let palette = decoder.palette().map_err(undecoded)?.as_chunks::<COLOURS>().0;
    let mut lines = frame.buffer.chunks_exact(usize::from(frame.width).max(1));
    let mut row = vec![WHITE; size.line().saturating_mul(COLOURS)];
    for down in 0..size.height {
        row.fill(WHITE);
        let line = if down < u32::from(frame.top) { None } else { lines.next() };
        let places = row.as_chunks_mut::<COLOURS>().0.iter_mut().skip(usize::from(frame.left));
        for (place, sign) in places.zip(line.unwrap_or_default()) {
            let seen = Some(*sign) != frame.transparent;
            *place = palette.get(usize::from(*sign)).filter(|_| seen).copied().unwrap_or(*place);
        }
        canvas.lay(&row);
    }
    canvas.finish(&[])
}

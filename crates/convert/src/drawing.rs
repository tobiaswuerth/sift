use std::ops::ControlFlow;

use sift_core::num::at;
use sift_proto::page::{DrawnPage, MOST_PIXELS, PIXEL_BYTES, PagesWanted};

use crate::fault::ConvertFault;

const ROW_STEP: usize = 4;
pub(crate) const TOO_NARROW: &str = "is less than one pixel wide at the size asked for";
pub(crate) const TOO_MANY_PIXELS: &str =
    "holds more than 4,194,304 pixels at the size asked for: ask for a shorter longest side";

pub type GivePage<'a> = dyn FnMut(u32, Result<DrawnPage, ConvertFault>) -> ControlFlow<()> + 'a;

pub(crate) fn give_each(
    wanted: &PagesWanted,
    give: &mut GivePage<'_>,
    drawn: impl Fn(u32) -> Result<DrawnPage, ConvertFault>,
) {
    for number in &wanted.pages {
        if give(*number, drawn(*number)).is_break() {
            break;
        }
    }
}

pub(crate) fn fitting(width: f32, height: f32, longest: u16) -> Result<(), ConvertFault> {
    let longest = f32::from(longest);
    let shortest = (width.min(height) * (longest / width.max(height))).round();
    if shortest < 1.0 {
        return Err(ConvertFault::Refused(TOO_NARROW.to_owned()));
    }
    if f64::from(shortest) * f64::from(longest) > f64::from(MOST_PIXELS) {
        return Err(ConvertFault::Refused(TOO_MANY_PIXELS.to_owned()));
    }
    Ok(())
}

pub(crate) fn packed(number: u32, width: u32, height: u32, padded: &[u8]) -> DrawnPage {
    let row = at(width).saturating_mul(at(PIXEL_BYTES));
    let rows = padded.chunks_exact(row.next_multiple_of(ROW_STEP)).filter_map(|padded| padded.get(..row));
    DrawnPage { number, width, height, pixels: rows.collect::<Vec<_>>().concat() }
}

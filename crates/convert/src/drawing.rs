use std::ops::ControlFlow;

use sift_core::num::at;
use sift_core::page::PageView;
use sift_proto::page::{DrawnPage, MOST_PIXELS, PIXEL_BYTES, PagesWanted};

use crate::fault::ConvertFault;

const ROW_STEP: usize = 4;
pub(crate) const TOO_NARROW: &str = "is less than one pixel wide at the size asked for";

pub type GivePage<'a> = dyn FnMut(&PageView, Result<DrawnPage, ConvertFault>) -> ControlFlow<()> + 'a;

pub(crate) fn give_each(
    wanted: &PagesWanted,
    give: &mut GivePage<'_>,
    drawn: impl Fn(&PageView) -> Result<DrawnPage, ConvertFault>,
) {
    for view in &wanted.pages {
        if give(view, drawn(view)).is_break() {
            break;
        }
    }
}

pub(crate) fn largest(longest: u16, fits: impl Fn(u16) -> bool) -> u16 {
    (1..=longest).rev().find(|side| fits(*side)).unwrap_or(0)
}

pub(crate) fn fitting(width: f32, height: f32, longest: u16) -> Result<u16, ConvertFault> {
    let shortest = |side: u16| (width.min(height) * (f32::from(side) / width.max(height))).round();
    let pixels = |side: u16| f64::from(shortest(side)) * f64::from(side);
    let side = largest(longest, |side| pixels(side) <= f64::from(MOST_PIXELS));
    if shortest(side) < 1.0 { Err(ConvertFault::Refused(TOO_NARROW.to_owned())) } else { Ok(side) }
}

pub(crate) fn packed(view: &PageView, width: u32, height: u32, padded: &[u8]) -> DrawnPage {
    let row = at(width).saturating_mul(at(PIXEL_BYTES));
    let rows = padded.chunks_exact(row.next_multiple_of(ROW_STEP)).filter_map(|padded| padded.get(..row));
    let pixels = rows.collect::<Vec<_>>().concat();
    DrawnPage { number: view.page, part: view.part, width, height, pixels }
}

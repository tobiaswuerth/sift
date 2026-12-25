use crate::lines::grey::GreyPage;
use crate::lines::spans::{floored, measure};
use crate::session::Breakdown;

pub const SHEET_LONG: usize = 1024;
pub const SHEET_SHORT: usize = 768;
pub const LONGEST_SHEET_SIDE: usize = 2560;
const LANDSCAPE: f64 = 1.15;
const FULL_TONE: f32 = 255.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetSize {
    pub height: usize,
    pub width: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Print {
    Usual,
    Dense,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SheetPlan {
    pub size: SheetSize,
    pub print: Print,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DetectorSheet {
    pub plan: SheetPlan,
    pub scale: f64,
    pub ink: Vec<f32>,
}

pub(super) fn inked(byte: u8) -> f32 {
    1.0 - f32::from(byte) / FULL_TONE
}

impl SheetPlan {
    #[must_use]
    pub fn usual(page: &GreyPage) -> Self {
        let lying = measure(page.width()) > LANDSCAPE * measure(page.height());
        let [height, width] = if lying { [SHEET_SHORT, SHEET_LONG] } else { [SHEET_LONG, SHEET_SHORT] };
        Self { size: SheetSize { height, width }, print: Print::Usual }
    }
}

impl DetectorSheet {
    pub fn laid(page: &GreyPage, plan: SheetPlan, hands: usize) -> Result<Self, Breakdown> {
        let SheetSize { height, width } = plan.size;
        let part = |side: usize, own: usize| measure(side) / measure(own.max(1));
        let scale = part(height, page.height()).min(part(width, page.width()));
        let fitted = |own: usize, side: usize| floored(measure(own) * scale).max(1).min(side);
        let small = page.resized([fitted(page.height(), height), fitted(page.width(), width)], hands)?;
        let mut ink = vec![0.0; height.saturating_mul(width)];
        for (line, held) in ink.chunks_mut(width.max(1)).zip(small.bytes().chunks(small.width().max(1))) {
            for (cell, byte) in line.iter_mut().zip(held) {
                *cell = inked(*byte);
            }
        }
        Ok(Self { plan, scale, ink })
    }
}

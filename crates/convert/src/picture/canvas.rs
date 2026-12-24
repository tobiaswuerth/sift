use sift_proto::page::DrawnPage;

use crate::fault::ConvertFault;
use crate::picture::ink::Ink;
use crate::picture::refusal::cut;
use crate::picture::shrinking::Shrinking;
use crate::picture::size::PictureSize;
use crate::picture::turning::{Reflection, turned};

pub(crate) const ONLY_PAGE: u32 = 1;

pub(crate) struct Canvas {
    size: PictureSize,
    shrinking: Shrinking,
    ink: Ink,
    colours: Vec<u8>,
}

impl Canvas {
    pub(crate) fn new(from: PictureSize, longest: u16, ink: Ink) -> Result<Self, ConvertFault> {
        let size = from.fitted(longest)?;
        Ok(Self { size, shrinking: Shrinking::new(from, size), ink, colours: Vec::new() })
    }

    pub(crate) fn lay(&mut self, row: &[u8]) {
        self.ink.mix(row, &mut self.colours);
        self.shrinking.lay(&self.colours);
    }

    pub(crate) fn lay_all(&mut self, rows: &[u8], from: PictureSize) {
        for row in rows.chunks_exact(from.line().saturating_mul(self.ink.samples()).max(1)) {
            self.lay(row);
        }
    }

    pub(crate) fn finish(self, reflections: &[Reflection]) -> Result<DrawnPage, ConvertFault> {
        let pixels = self.shrinking.finish().ok_or_else(cut)?;
        let page = DrawnPage { number: ONLY_PAGE, part: 0, width: self.size.width, height: self.size.height, pixels };
        Ok(turned(page, reflections))
    }
}

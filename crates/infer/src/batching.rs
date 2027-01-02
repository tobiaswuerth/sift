use sift_core::num::at;

use crate::patches::{PatchBatch, PatchGrid, Patched};
use crate::prompting::MOST_ROWS_WRITING;
use crate::reader_engines::ReaderBoxes;
use crate::rounding::Shapes;
use crate::session::Runtime;
use crate::session::staffing::threads;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderBatching {
    pub rows: usize,
    pub sight_rows: usize,
    pub prompt_rows: usize,
    pub room: usize,
    pub hands: usize,
    pub shapes: Shapes,
}

impl ReaderBatching {
    #[must_use]
    pub const fn whole(room: usize) -> Self {
        Self {
            rows: MOST_ROWS_WRITING,
            sight_rows: MOST_ROWS_WRITING,
            prompt_rows: MOST_ROWS_WRITING,
            room,
            hands: 1,
            shapes: Shapes::Exact,
        }
    }

    #[must_use]
    pub fn on_engines(boxes: &ReaderBoxes, runtime: &Runtime) -> Self {
        Self {
            rows: at(boxes.rows),
            sight_rows: at(boxes.pictures),
            prompt_rows: at(boxes.prompt_rows),
            room: at(boxes.room),
            hands: threads(runtime),
            shapes: Shapes::Exact,
        }
    }

    #[must_use]
    pub const fn at_once(&self, asked: usize) -> usize {
        if self.rows < MOST_ROWS_WRITING { self.rows } else { asked }
    }

    #[must_use]
    pub fn parted(&self) -> Option<usize> {
        (2..self.rows).find(|rows| self.shapes.parts(*rows, self.prompt_rows).len() > 1)
    }

    pub fn sights(self, pictures: &[Patched], grid: PatchGrid) -> impl Iterator<Item = PatchBatch> {
        let mut left = pictures;
        self.shapes.parts(pictures.len(), self.sight_rows).into_iter().map(move |rows| {
            let (part, later) = left.split_at(rows);
            left = later;
            PatchBatch::of(part, grid, self.shapes)
        })
    }
}

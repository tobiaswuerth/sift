use sift_core::num::at;

use crate::prompting::MOST_ROWS_WRITING;
use crate::reader_engines::ReaderBoxes;
use crate::session::Runtime;
use crate::session::staffing::threads;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderBatching {
    pub rows: usize,
    pub sight_rows: usize,
    pub prompt_rows: usize,
    pub room: usize,
    pub hands: usize,
}

impl ReaderBatching {
    #[must_use]
    pub const fn whole(room: usize) -> Self {
        Self { rows: MOST_ROWS_WRITING, sight_rows: MOST_ROWS_WRITING, prompt_rows: MOST_ROWS_WRITING, room, hands: 1 }
    }

    #[must_use]
    pub fn on_engines(boxes: &ReaderBoxes, runtime: &Runtime) -> Self {
        Self {
            rows: at(boxes.rows),
            sight_rows: at(boxes.pictures),
            prompt_rows: at(boxes.prompt_rows),
            room: at(boxes.room),
            hands: threads(runtime),
        }
    }

    #[must_use]
    pub const fn at_once(&self, asked: usize) -> usize {
        if self.rows < MOST_ROWS_WRITING { self.rows } else { asked }
    }
}

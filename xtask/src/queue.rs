use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::holds::whole;

const PLACES: usize = 16;
const FIRST: &str = "lock";
const BEHIND: &str = "line-";

pub struct Position {
    number: usize,
    held: File,
}

impl Position {
    #[must_use]
    pub const fn first(&self) -> bool {
        self.number == 0
    }

    pub fn leave(self) {
        drop(self.held);
    }
}

fn file(folder: &Path, number: usize) -> PathBuf {
    if number == 0 { folder.join(FIRST) } else { folder.join(format!("{BEHIND}{number}")) }
}

pub fn taken(folder: &Path) -> io::Result<bool> {
    Ok(whole(&file(folder, 0))?.is_none())
}

pub fn advanced(folder: &Path, place: Option<Position>) -> io::Result<Option<Position>> {
    let behind = place.as_ref().map_or(PLACES, |place| place.number);
    let mut nearest = place;
    for number in (0..behind).rev() {
        let Some(held) = whole(&file(folder, number))? else { break };
        nearest = Some(Position { number, held });
    }
    Ok(nearest)
}

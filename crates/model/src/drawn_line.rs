const GLYPH_ROWS: usize = 7;
const GLYPH_COLUMNS: usize = 5;
const GLYPH_STEP: usize = GLYPH_COLUMNS + 1;
const INK: u8 = 20;
const PAPER: u8 = 250;
const TONES_A_DOT: usize = 3;
const HARBOUR: [[&str; GLYPH_ROWS]; 7] = [
    ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
    [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"],
    ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
    ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."],
    [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
    ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."],
    ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"],
];

pub struct ReferencePage {
    pub height: usize,
    pub width: usize,
    pub pixels: Vec<u8>,
}

pub(crate) struct WordPlace {
    pub(crate) height: usize,
    pub(crate) width: usize,
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) dot: usize,
}

fn inked(row: usize, column: usize) -> bool {
    let glyph = HARBOUR.get(column.div_euclid(GLYPH_STEP)).and_then(|glyph| glyph.get(row));
    glyph.and_then(|line| line.as_bytes().get(column.rem_euclid(GLYPH_STEP))) == Some(&b'#')
}

impl WordPlace {
    fn tone(&self, row: usize, column: usize) -> u8 {
        let part = |place: usize, first: usize| place.checked_sub(first).and_then(|from| from.checked_div(self.dot));
        let ink = part(row, self.top).zip(part(column, self.left)).is_some_and(|(row, column)| inked(row, column));
        if ink { INK } else { PAPER }
    }

    pub(crate) fn drawn(&self) -> ReferencePage {
        let dots = (0..self.height).flat_map(|row| (0..self.width).map(move |column| [row, column]));
        let pixels = dots.flat_map(|[row, column]| [self.tone(row, column); TONES_A_DOT]).collect();
        ReferencePage { height: self.height, width: self.width, pixels }
    }
}

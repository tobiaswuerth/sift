const GLYPH_ROWS: usize = 7;
const GLYPH_COLUMNS: usize = 5;
const GLYPH_STEP: usize = GLYPH_COLUMNS + 1;
const LINE_STEP: usize = 12;
const INK: u8 = 20;
const PAPER: u8 = 250;
const TONES_A_DOT: usize = 3;

struct Glyph {
    letter: u8,
    rows: [&'static str; GLYPH_ROWS],
}

const GLYPHS: [Glyph; 6] = [
    Glyph { letter: b'H', rows: ["#...#", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"] },
    Glyph { letter: b'A', rows: [".###.", "#...#", "#...#", "#####", "#...#", "#...#", "#...#"] },
    Glyph { letter: b'R', rows: ["####.", "#...#", "#...#", "####.", "#.#..", "#..#.", "#...#"] },
    Glyph { letter: b'B', rows: ["####.", "#...#", "#...#", "####.", "#...#", "#...#", "####."] },
    Glyph { letter: b'O', rows: [".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."] },
    Glyph { letter: b'U', rows: ["#...#", "#...#", "#...#", "#...#", "#...#", "#...#", ".###."] },
];

pub struct ReferencePage {
    pub height: usize,
    pub width: usize,
    pub pixels: Vec<u8>,
}

pub(crate) struct WordsPlace {
    pub(crate) height: usize,
    pub(crate) width: usize,
    pub(crate) top: usize,
    pub(crate) left: usize,
    pub(crate) dot: usize,
    pub(crate) lines: &'static [&'static str],
}

impl WordsPlace {
    fn inked(&self, row: usize, column: usize) -> bool {
        let line = self.lines.get(row.div_euclid(LINE_STEP)).map(|line| line.as_bytes());
        let letter = line.and_then(|line| line.get(column.div_euclid(GLYPH_STEP)));
        let glyph = letter.and_then(|letter| GLYPHS.iter().find(|glyph| glyph.letter == *letter));
        let dots = glyph.and_then(|glyph| glyph.rows.get(row.rem_euclid(LINE_STEP)));
        dots.and_then(|dots| dots.as_bytes().get(column.rem_euclid(GLYPH_STEP))) == Some(&b'#')
    }

    fn tone(&self, row: usize, column: usize) -> u8 {
        let part = |place: usize, first: usize| place.checked_sub(first).and_then(|from| from.checked_div(self.dot));
        let ink = part(row, self.top).zip(part(column, self.left)).is_some_and(|(row, column)| self.inked(row, column));
        if ink { INK } else { PAPER }
    }

    pub(crate) fn drawn(&self) -> ReferencePage {
        let dots = (0..self.height).flat_map(|row| (0..self.width).map(move |column| [row, column]));
        let pixels = dots.flat_map(|[row, column]| [self.tone(row, column); TONES_A_DOT]).collect();
        ReferencePage { height: self.height, width: self.width, pixels }
    }
}

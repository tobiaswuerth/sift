const GLYPH_ROWS: usize = 7;
const GLYPH_COLUMNS: usize = 5;
const GLYPH_STEP: usize = GLYPH_COLUMNS + 1;
const DOT_SIDE: usize = 3;
const TOP: usize = 40;
const LEFT: usize = 32;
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
pub(crate) const DRAWN_HEIGHT: usize = 512;
pub(crate) const DRAWN_WIDTH: usize = 768;

fn inked(row: usize, column: usize) -> bool {
    let (Some(row), Some(column)) = (row.checked_sub(TOP), column.checked_sub(LEFT)) else { return false };
    let glyph = HARBOUR.get(column.div_euclid(GLYPH_STEP)).and_then(|glyph| glyph.get(row));
    glyph.and_then(|line| line.as_bytes().get(column.rem_euclid(GLYPH_STEP))) == Some(&b'#')
}

pub(crate) fn drawn_line() -> Vec<u8> {
    let dots = (0..DRAWN_HEIGHT).flat_map(|row| (0..DRAWN_WIDTH).map(move |column| [row, column]));
    let tone = |[row, column]: [usize; 2]| {
        if inked(row.div_euclid(DOT_SIDE), column.div_euclid(DOT_SIDE)) { INK } else { PAPER }
    };
    dots.flat_map(|dot| [tone(dot); TONES_A_DOT]).collect()
}

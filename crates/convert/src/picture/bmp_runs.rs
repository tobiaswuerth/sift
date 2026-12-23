use crate::picture::canvas::Canvas;
use crate::picture::ink::{COLOURS, WHITE};
use crate::picture::signs::signs;
use crate::picture::size::PictureSize;

const END_OF_LINE: u8 = 0;
const END_OF_PICTURE: u8 = 1;
const SKIP: u8 = 2;

pub(crate) struct BitmapRuns<'a> {
    rest: &'a [u8],
    bits: u32,
    size: PictureSize,
    across: usize,
    down: u32,
    row: Vec<u8>,
}

impl<'a> BitmapRuns<'a> {
    pub(crate) fn new(rest: &'a [u8], bits: u32, size: PictureSize) -> Self {
        let row = vec![WHITE; size.line().saturating_mul(COLOURS)];
        Self { rest, bits, size, across: 0, down: 0, row }
    }

    pub(crate) fn lay(mut self, canvas: &mut Canvas, colour: impl Fn(u8) -> [u8; COLOURS]) {
        while self.down < self.size.height {
            if self.step(canvas, &colour).is_none() {
                break;
            }
        }
        if self.across >= self.size.line() {
            self.close(canvas, 1);
        }
    }

    fn step(&mut self, canvas: &mut Canvas, colour: impl Fn(u8) -> [u8; COLOURS]) -> Option<()> {
        match self.pair()? {
            [0, END_OF_LINE] => self.close(canvas, 1),
            [0, END_OF_PICTURE] => self.close(canvas, self.size.height),
            [0, SKIP] => {
                let [across, down] = self.pair()?;
                let place = self.across.saturating_add(usize::from(across));
                self.close(canvas, u32::from(down));
                self.across = place;
            }
            [0, count] => {
                let count = usize::from(count);
                let bytes = if self.bits == 4 { count.div_ceil(2) } else { count };
                let held = self.rest.split_off(..bytes.next_multiple_of(2))?;
                self.paint(signs(held, self.bits).take(count).map(colour));
            }
            [count, sign] => {
                let pair = [sign];
                self.paint(signs(&pair, self.bits).cycle().take(usize::from(count)).map(colour));
            }
        }
        Some(())
    }

    fn pair(&mut self) -> Option<[u8; 2]> {
        self.rest.split_off(..2)?.first_chunk::<2>().copied()
    }

    fn paint(&mut self, colours: impl Iterator<Item = [u8; COLOURS]>) {
        let places = self.row.as_chunks_mut::<COLOURS>().0.iter_mut().skip(self.across);
        let painted = places.zip(colours).map(|(place, colour)| *place = colour).count();
        self.across = self.across.saturating_add(painted);
    }

    fn close(&mut self, canvas: &mut Canvas, lines: u32) {
        for _ in 0..lines.min(self.size.height.saturating_sub(self.down)) {
            canvas.lay(&self.row);
            self.row.fill(WHITE);
            self.down = self.down.saturating_add(1);
            self.across = 0;
        }
    }
}

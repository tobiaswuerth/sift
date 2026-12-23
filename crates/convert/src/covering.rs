use crate::painting::Patch;

const CELLS_ACROSS: u8 = 32;
const ACROSS: usize = 32;
const BARE_SHARE: usize = 4;

pub(crate) struct PictureCover {
    page: Patch,
    cells: [[bool; ACROSS]; ACROSS],
}

impl PictureCover {
    pub(crate) const fn of(page: Patch) -> Self {
        Self { page, cells: [[false; ACROSS]; ACROSS] }
    }

    pub(crate) fn cover(&mut self, patch: &Patch) {
        let Self { page, cells } = self;
        let (across, up) = (patch.left..patch.right, patch.bottom..patch.top);
        let rows = cells.iter_mut().zip(centres(page.bottom, page.high())).filter(|(_, y)| up.contains(y));
        for (row, _) in rows {
            let inside = row.iter_mut().zip(centres(page.left, page.wide())).filter(|(_, x)| across.contains(x));
            inside.for_each(|(cell, _)| *cell = true);
        }
    }

    pub(crate) fn mostly(&self) -> bool {
        let bare = self.cells.iter().flatten().filter(|covered| !**covered).count();
        bare.saturating_mul(BARE_SHARE) <= ACROSS.saturating_mul(ACROSS)
    }
}

fn centres(from: f32, size: f32) -> impl Iterator<Item = f32> {
    (0..CELLS_ACROSS).map(move |cell| ((f32::from(cell) + 0.5) / f32::from(CELLS_ACROSS)).mul_add(size, from))
}

use crate::rounding::Shapes;
use crate::session::Breakdown;

const PRESENT: i64 = 1;
const ABSENT: i64 = 0;
const PADDING: i64 = 0;
pub const TOKEN_STEP: usize = 32;
const TOKEN_PARTS: usize = 16;
const RUNG_PARTS: usize = 4;
const RUNG_KEPT: usize = 3;

#[derive(Clone, Copy)]
pub struct Bounds {
    pub most: usize,
    pub fewest: usize,
    pub known: u32,
    pub rows: usize,
    pub area: usize,
    pub shapes: Shapes,
}

pub struct Padded {
    pub ids: Vec<i64>,
    pub mask: Vec<i64>,
    pub asked: usize,
    pub rows: usize,
    pub tokens: usize,
}

impl Padded {
    #[must_use]
    pub fn kept<'a>(&self, width: usize, values: &'a [f32]) -> Option<&'a [f32]> {
        let whole = self.rows.checked_mul(width)?;
        let asked = self.asked.checked_mul(width)?;
        if whole == values.len() { values.get(..asked) } else { None }
    }
}

#[must_use]
pub const fn rung(rows: usize) -> usize {
    let whole = rows.next_power_of_two();
    let between = whole.div_euclid(RUNG_PARTS).saturating_mul(RUNG_KEPT);
    if between >= rows { between } else { whole }
}

fn stepped(tokens: usize) -> usize {
    let step = tokens.next_power_of_two().div_euclid(TOKEN_PARTS).max(TOKEN_STEP);
    tokens.div_ceil(step).saturating_mul(step)
}

impl Bounds {
    #[must_use]
    pub fn lone_lengths(self) -> Vec<usize> {
        let first = (self.shapes == Shapes::Laddered).then(|| stepped(self.fewest).min(self.most));
        let longer = |length: &usize| (*length < self.most).then(|| stepped(length.saturating_add(1)).min(self.most));
        std::iter::successors(first, longer).collect()
    }
}

pub fn require_sound(rows: &[Vec<u32>], bounds: Bounds) -> Result<(), Breakdown> {
    if rows.iter().any(Vec::is_empty) {
        return Err(Breakdown::Empty);
    }
    if let Some(row) = rows.iter().find(|row| row.len() > bounds.most) {
        return Err(Breakdown::Long { tokens: row.len(), most: bounds.most });
    }
    if let Some(id) = rows.iter().flatten().copied().find(|id| *id >= bounds.known) {
        return Err(Breakdown::Unknown { id, known: bounds.known });
    }
    Ok(())
}

pub fn padded(rows: &[Vec<u32>], bounds: Bounds) -> Result<Padded, Breakdown> {
    require_sound(rows, bounds)?;
    let longest = rows.iter().map(Vec::len).max().unwrap_or_default().max(bounds.fewest);
    let mut padding = match bounds.shapes {
        Shapes::Exact => {
            Padded { ids: Vec::new(), mask: Vec::new(), asked: rows.len(), rows: rows.len(), tokens: longest }
        }
        Shapes::Laddered => Padded {
            ids: Vec::new(),
            mask: Vec::new(),
            asked: rows.len(),
            rows: rung(rows.len()).min(bounds.rows).max(rows.len()),
            tokens: stepped(longest).min(bounds.most),
        },
    };
    let filling = rows.first().into_iter().cycle().take(padding.rows.saturating_sub(rows.len()));
    for row in rows.iter().chain(filling) {
        for column in 0..padding.tokens {
            let id = row.get(column).map(|id| i64::from(*id));
            padding.ids.push(id.unwrap_or(PADDING));
            padding.mask.push(id.map_or(ABSENT, |_| PRESENT));
        }
    }
    Ok(padding)
}

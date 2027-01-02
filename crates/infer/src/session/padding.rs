use sift_core::num::at;
use sift_model::prepared_shapes::CallsFilled;
pub use sift_model::prepared_shapes::{CallFilling, RowsShape};
use sift_proto::lengths::RowLengths;

use crate::session::Breakdown;

const PRESENT: i64 = 1;
const ABSENT: i64 = 0;
const PADDING: i64 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub lengths: RowLengths,
    pub fewest: usize,
    pub known: u32,
    pub rows: usize,
    pub filled: Option<CallFilling>,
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

impl Bounds {
    #[must_use]
    pub fn most(self) -> usize {
        at(self.lengths.most)
    }

    #[must_use]
    pub fn parts(self, rows: &[Vec<u32>]) -> Vec<&[Vec<u32>]> {
        let Some(filling) = self.filled else { return rows.chunks(self.rows.max(1)).collect() };
        let mut parts = Vec::new();
        let mut left = rows;
        while !left.is_empty() {
            let (part, after) = left.split_at(self.fitting(filling, left));
            parts.push(part);
            left = after;
        }
        parts
    }

    fn fitting(self, filling: CallFilling, rows: &[Vec<u32>]) -> usize {
        let mut longest = self.fewest;
        let fits = |(count, row): &(usize, &Vec<u32>)| {
            longest = longest.max(row.len());
            *count <= filling.full(self.lengths.rung(longest), self.rows)
        };
        (1..).zip(rows).take_while(fits).count()
    }

    fn rows_at(self, tokens: usize, asked: usize) -> usize {
        let Some(filling) = self.filled else { return asked };
        let most = filling.full(tokens, self.rows);
        filling.steps.into_iter().map(|step| step.min(most)).find(|step| *step >= asked).unwrap_or(asked)
    }

    #[must_use]
    pub fn shapes(self) -> Vec<RowsShape> {
        let Self { lengths, fewest, rows, filled, .. } = self;
        filled.map_or_default(|filling| CallsFilled { lengths, fewest, rows, filling }.shapes())
    }
}

pub fn require_sound(rows: &[Vec<u32>], bounds: Bounds) -> Result<(), Breakdown> {
    if rows.iter().any(Vec::is_empty) {
        return Err(Breakdown::Empty);
    }
    if let Some(row) = rows.iter().find(|row| row.len() > bounds.most()) {
        return Err(Breakdown::Long { tokens: row.len(), most: bounds.most() });
    }
    if let Some(id) = rows.iter().flatten().copied().find(|id| *id >= bounds.known) {
        return Err(Breakdown::Unknown { id, known: bounds.known });
    }
    Ok(())
}

pub fn padded(rows: &[Vec<u32>], bounds: Bounds) -> Result<Padded, Breakdown> {
    require_sound(rows, bounds)?;
    let tokens = bounds.lengths.rung(rows.iter().map(Vec::len).max().unwrap_or_default().max(bounds.fewest));
    let filled = bounds.rows_at(tokens, rows.len());
    let mut padding = Padded { ids: Vec::new(), mask: Vec::new(), asked: rows.len(), rows: filled, tokens };
    let filling = rows.first().into_iter().cycle().take(filled.saturating_sub(rows.len()));
    for row in rows.iter().chain(filling) {
        for column in 0..padding.tokens {
            let id = row.get(column).map(|id| i64::from(*id));
            padding.ids.push(id.unwrap_or(PADDING));
            padding.mask.push(id.map_or(ABSENT, |_| PRESENT));
        }
    }
    Ok(padding)
}

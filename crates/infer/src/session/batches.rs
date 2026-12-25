use std::cmp::Reverse;
use std::sync::Arc;

use sift_core::time::{Clock, Deadline};

use crate::session::Breakdown;
use crate::session::padding::Bounds;

pub struct Produced {
    pub width: usize,
    pub values: Vec<f32>,
}

#[derive(Clone)]
pub struct CallDue {
    pub clock: Arc<dyn Clock>,
    pub until: Deadline,
}

pub struct Rejoined {
    width: Option<usize>,
    rows: Vec<Option<Vec<f32>>>,
}

fn length_of(lengths: &[usize], at: usize, bounds: Bounds) -> usize {
    lengths.get(at).copied().unwrap_or_default().max(bounds.fewest)
}

#[must_use]
pub fn cut(lengths: &[usize], bounds: Bounds) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..lengths.len()).collect();
    let longest = order.iter().map(|at| length_of(lengths, *at, bounds)).max().unwrap_or_default();
    if lengths.len() <= bounds.rows && lengths.len().saturating_mul(longest) <= bounds.area {
        return if order.is_empty() { Vec::new() } else { vec![order] };
    }
    order.sort_by_key(|at| Reverse(length_of(lengths, *at, bounds)));
    let mut batches = Vec::new();
    let mut rest = order.as_slice();
    while let Some(first) = rest.first() {
        let room = bounds.area.checked_div(length_of(lengths, *first, bounds)).unwrap_or(1);
        let taken = room.clamp(1, bounds.rows.max(1)).min(rest.len());
        let (batch, later) = rest.split_at(taken);
        batches.push(batch.to_vec());
        rest = later;
    }
    batches
}

pub struct BatchedCall<'a> {
    pub lengths: &'a [usize],
    pub bounds: Bounds,
    pub due: Option<CallDue>,
}

impl BatchedCall<'_> {
    pub fn run(&self, mut run: impl FnMut(&[usize]) -> Result<Produced, Breakdown>) -> Result<Produced, Breakdown> {
        let mut rejoined = Rejoined::of(self.lengths.len());
        for batch in cut(self.lengths, self.bounds) {
            if self.due.as_ref().is_some_and(|due| due.until.passed(due.clock.as_ref())) {
                return Err(Breakdown::Overdue);
            }
            let Produced { width, values } = run(&batch)?;
            rejoined.place(&batch, width, &values)?;
        }
        rejoined.whole()
    }
}

impl Rejoined {
    #[must_use]
    pub fn of(count: usize) -> Self {
        Self { width: None, rows: vec![None; count] }
    }

    pub fn place(&mut self, batch: &[usize], width: usize, values: &[f32]) -> Result<(), Breakdown> {
        if let Some(before) = self.width.filter(|before| *before != width) {
            return Err(Breakdown::Shape(format!("a batch answered with width {width} after one with {before}")));
        }
        if width == 0 || batch.len().checked_mul(width) != Some(values.len()) {
            let found = format!("{} rows of width {width} answered with {} values", batch.len(), values.len());
            return Err(Breakdown::Shape(found));
        }
        self.width = Some(width);
        let count = self.rows.len();
        for (at, vector) in batch.iter().zip(values.chunks_exact(width)) {
            let Some(place) = self.rows.get_mut(*at) else {
                return Err(Breakdown::Shape(format!("an answer for row {at} of a call of {count} rows")));
            };
            *place = Some(vector.to_vec());
        }
        Ok(())
    }

    pub fn whole(self) -> Result<Produced, Breakdown> {
        let count = self.rows.len();
        let answered: Vec<Vec<f32>> = self.rows.into_iter().flatten().collect();
        match self.width {
            Some(width) if answered.len() == count => Ok(Produced { width, values: answered.concat() }),
            Some(_) | None => Err(Breakdown::Shape(format!("{} of {count} rows were answered", answered.len()))),
        }
    }
}

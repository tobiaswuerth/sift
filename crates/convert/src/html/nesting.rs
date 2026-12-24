use super::grid::{Grid, Said, SaidCell};
use super::markup::Began;
use crate::blocks::{MOST_PIECES, TOO_MANY_PIECES};
use crate::fault::ConvertFault;

const DEEPEST_TABLE: usize = 32;

#[derive(Default)]
pub(super) struct Nesting {
    grids: Vec<Grid>,
    flattened: usize,
}

impl Nesting {
    pub(super) const fn is_open(&self) -> bool {
        !self.grids.is_empty()
    }

    pub(super) fn open(&mut self) {
        if self.grids.len() >= DEEPEST_TABLE || self.grids.last().is_some_and(Grid::flattens) {
            self.flattened = self.flattened.saturating_add(1);
        } else {
            self.grids.push(Grid::new());
        }
    }

    pub(super) fn close(&mut self) -> Result<Vec<Said>, ConvertFault> {
        if self.flattened > 0 {
            self.flattened = self.flattened.saturating_sub(1);
            return Ok(Vec::new());
        }
        let given = self.grids.pop().map_or_else(|| Ok(Vec::new()), Grid::finish)?;
        self.give(given)
    }

    pub(super) fn give(&mut self, said: Vec<Said>) -> Result<Vec<Said>, ConvertFault> {
        let given = passed(&mut self.grids, said);
        self.check_weight().map(|()| given)
    }

    pub(super) fn open_cell(&mut self, element: &Began<'_>) -> Result<(), ConvertFault> {
        self.innermost().map_or(Ok(()), |grid| grid.open_cell(SaidCell::of(element)))
    }

    pub(super) fn close_cell(&mut self) -> Result<(), ConvertFault> {
        self.innermost().map_or(Ok(()), Grid::close_cell)
    }

    pub(super) fn end_row(&mut self) -> Result<Vec<Said>, ConvertFault> {
        let given = self.innermost().map_or_else(|| Ok(Vec::new()), Grid::end_row)?;
        self.check_weight()?;
        let around = self.grids.len().saturating_sub(1);
        Ok(passed(self.grids.get_mut(..around).unwrap_or_default(), given))
    }

    fn check_weight(&self) -> Result<(), ConvertFault> {
        let held = self.grids.iter().fold(0_usize, |total, grid| total.saturating_add(grid.weight()));
        if held > MOST_PIECES { Err(ConvertFault::Refused(TOO_MANY_PIECES.to_owned())) } else { Ok(()) }
    }

    fn innermost(&mut self) -> Option<&mut Grid> {
        self.grids.last_mut().filter(|_| self.flattened == 0)
    }
}

fn passed(grids: &mut [Grid], said: Vec<Said>) -> Vec<Said> {
    grids.iter_mut().rev().fold(said, |said, grid| said.into_iter().flat_map(|said| grid.hold(said)).collect())
}

use std::collections::VecDeque;

use sift_encode::{CallShape, Encoder, TextRole, WorkerFault};

use crate::pass::directed;

pub const CONTROL: &str = "Plain sentences like this one have a vector in every model.";

pub type Judged = Option<Vec<f32>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallCut {
    pub kept: usize,
    pub vouched: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Controlled {
    pub rows: Vec<Vec<u32>>,
    pub cut: CallCut,
}

pub struct Unasked {
    rows: VecDeque<Vec<u32>>,
    control: Option<Vec<u32>>,
    bare: bool,
}

pub fn control(encoder: &dyn Encoder) -> Result<Vec<u32>, WorkerFault> {
    encoder.tokens(CONTROL, TextRole::Passage)
}

impl Unasked {
    #[must_use]
    pub fn new(rows: Vec<Vec<u32>>, control: Option<Vec<u32>>) -> Self {
        Self { rows: rows.into(), control, bare: false }
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty() && !self.bare
    }

    fn fitting(&self, shape: CallShape, beside: &[u32]) -> usize {
        let extra = usize::from(!beside.is_empty());
        let mut reach = beside.len();
        let admitted = |(taken, row): &(usize, &Vec<u32>)| {
            reach = reach.max(row.len());
            shape.admits(taken.saturating_add(1).saturating_add(extra), reach)
        };
        self.rows.iter().enumerate().take_while(admitted).count()
    }

    #[must_use]
    pub fn call(&self, shape: CallShape) -> Controlled {
        let taken = |count: usize| self.rows.iter().take(count).cloned();
        let Some(control) = &self.control else {
            let kept = self.fitting(shape, &[]).max(1).min(self.rows.len());
            return Controlled { rows: taken(kept).collect(), cut: CallCut { kept, vouched: false } };
        };
        if self.bare {
            return Controlled { rows: vec![control.clone()], cut: CallCut { kept: 0, vouched: true } };
        }
        match self.fitting(shape, control) {
            0 => Controlled { rows: taken(1).collect(), cut: CallCut { kept: self.rows.len().min(1), vouched: false } },
            kept => Controlled {
                rows: taken(kept).chain([control.clone()]).collect(),
                cut: CallCut { kept, vouched: true },
            },
        }
    }

    pub fn pass(&mut self, cut: CallCut) {
        self.rows.drain(..cut.kept.min(self.rows.len()));
        self.bare = self.control.is_some() && !cut.vouched;
    }
}

#[must_use]
pub fn vouched(mut answered: Vec<Judged>, kept: usize, width: usize) -> Option<Vec<Judged>> {
    let sound = |control: &Judged| control.as_ref().is_some_and(|control| directed(control, width).is_some());
    let whole = answered.get(kept..)?.iter().all(sound);
    answered.truncate(kept);
    whole.then_some(answered)
}

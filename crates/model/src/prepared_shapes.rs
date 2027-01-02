use std::collections::BTreeMap;

use sift_core::hash::ContentHash;
use sift_core::num::at;
use sift_proto::lengths::RowLengths;

use crate::formula::{MASK_INPUT, Purpose, TOKEN_INPUT};
use crate::prepared_rows::{FullCalls, PreparedRows, ROW_STEPS};
use crate::profile::{Compiler, Profile, fewest_tokens, profile};
use crate::rung::Rung;

pub const ROWS_PART: &str = "rows";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapeRange {
    pub least: String,
    pub usual: String,
    pub most: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GraphTaken {
    Between(ShapeRange),
    Singly { side: &'static str, left: &'static str },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct RowsShape {
    pub rows: usize,
    pub tokens: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallFilling {
    pub area: usize,
    pub steps: [usize; ROW_STEPS],
}

impl CallFilling {
    #[must_use]
    pub fn full(self, tokens: usize, most: usize) -> usize {
        self.area.checked_div(tokens).unwrap_or(0).clamp(1, most.max(1))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallsFilled {
    pub lengths: RowLengths,
    pub fewest: usize,
    pub rows: usize,
    pub filling: CallFilling,
}

impl CallsFilled {
    #[must_use]
    pub fn of(calls: &FullCalls, longest: u32) -> Self {
        let FullCalls { lengths, steps, area, .. } = *calls;
        let rows = at(steps.into_iter().max().unwrap_or(1));
        Self {
            lengths,
            fewest: at(fewest_tokens(longest)),
            rows,
            filling: CallFilling { area: at(area), steps: steps.map(at) },
        }
    }

    #[must_use]
    pub fn shapes(self) -> Vec<RowsShape> {
        let Self { lengths, fewest, rows, filling } = self;
        let rungs: Vec<usize> = lengths.rungs(fewest).collect();
        let shape = |step: usize, tokens: usize| RowsShape { rows: step.min(filling.full(tokens, rows)), tokens };
        let stepped = |step: usize| rungs.iter().map(move |tokens| shape(step, *tokens)).collect::<Vec<_>>();
        let mut shapes: Vec<RowsShape> = Vec::new();
        for next in filling.steps.into_iter().flat_map(stepped) {
            shapes.extend((!shapes.contains(&next)).then_some(next));
        }
        shapes
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShapesAsked {
    pub parts: BTreeMap<&'static str, GraphTaken>,
    pub ahead: Vec<RowsShape>,
}

#[must_use]
pub fn ranged(profile: Profile) -> ShapeRange {
    let Profile { smallest, optimal, largest } = profile;
    let [least, usual, most] = [smallest, optimal, largest].map(|size| size.written(TOKEN_INPUT, MASK_INPUT));
    ShapeRange { least, usual, most }
}

#[must_use]
pub fn row_shapes(purpose: Purpose, most: Rung) -> ShapesAsked {
    let taken = GraphTaken::Between(ranged(profile(purpose, most, Compiler::Rtx)));
    let PreparedRows { bulk, searches } = PreparedRows::of(purpose, most);
    let calls = std::iter::once(searches).chain(bulk);
    let ahead = calls.flat_map(|calls| CallsFilled::of(&calls, most.tokens).shapes()).collect();
    ShapesAsked { parts: BTreeMap::from([(ROWS_PART, taken)]), ahead }
}

#[must_use]
pub fn shapes_hash(parts: &BTreeMap<&'static str, GraphTaken>, ahead: &[RowsShape]) -> ContentHash {
    let shaped = |(part, taken): (&&str, &GraphTaken)| match taken {
        GraphTaken::Between(ShapeRange { least, usual, most }) => format!("{part}\n{least}\n{usual}\n{most}\n"),
        GraphTaken::Singly { side, left } => format!("{part}\n{side} 1\nwithout {left}\n"),
    };
    let met = |shape: &RowsShape| format!("{}x{}\n", shape.rows, shape.tokens);
    let asked: String = parts.iter().map(shaped).chain(ahead.iter().map(met)).collect();
    ContentHash::of(asked.as_bytes())
}

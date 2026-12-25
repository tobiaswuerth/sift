use sift_core::num::at;
use sift_model::formula::{Formula, Purpose};

const SMALLEST_ROWS: u32 = 1;
const SMALLEST_TOKENS: u32 = 8;
const USUAL_ROWS: u32 = 16;
const USUAL_TOKENS: u32 = 256;
const RANKED_TOGETHER: u32 = 20;
const RANKED_TOKENS: u32 = 384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Compiler {
    Rtx,
    TensorRt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Dimensions {
    pub(crate) rows: u32,
    pub(crate) tokens: u32,
}

impl Dimensions {
    pub(crate) fn written(self, tokens_input: &str, mask_input: &str) -> String {
        let Self { rows, tokens } = self;
        format!("{tokens_input}:{rows}x{tokens},{mask_input}:{rows}x{tokens}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Profile {
    pub(crate) smallest: Dimensions,
    pub(crate) optimal: Dimensions,
    pub(crate) largest: Dimensions,
}

impl Profile {
    pub(crate) fn narrowed(self, rows: u32) -> Self {
        let optimal = Dimensions { rows: self.optimal.rows.min(rows), ..self.optimal };
        Self { optimal, largest: Dimensions { rows, ..self.largest }, ..self }
    }
}

pub(crate) fn fewest_tokens(formula: &Formula) -> u32 {
    formula.longest_row().min(SMALLEST_TOKENS)
}

pub(crate) fn profile(formula: &Formula, compiler: Compiler) -> Profile {
    let largest = Dimensions { rows: formula.most_rows(), tokens: formula.longest_row() };
    let smallest = Dimensions { rows: SMALLEST_ROWS, tokens: fewest_tokens(formula) };
    let usual = match (compiler, formula.kind) {
        (Compiler::TensorRt, Purpose::Ranking) => Dimensions { rows: RANKED_TOGETHER, tokens: RANKED_TOKENS },
        (Compiler::TensorRt, Purpose::Embedding) => Dimensions { rows: USUAL_ROWS, tokens: USUAL_TOKENS },
        (Compiler::Rtx, Purpose::Embedding | Purpose::Ranking) => {
            Dimensions { rows: largest.rows, tokens: USUAL_TOKENS }
        }
    };
    let optimal = Dimensions {
        rows: usual.rows.min(largest.rows),
        tokens: usual.tokens.min(largest.tokens).max(smallest.tokens),
    };
    Profile { smallest, optimal, largest }
}

pub(crate) fn usual_area(formula: &Formula, compiler: Compiler) -> usize {
    let Profile { optimal, .. } = profile(formula, compiler);
    at(optimal.rows).saturating_mul(at(optimal.tokens))
}

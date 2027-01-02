use crate::formula::Purpose;
use crate::prepared_rows::USUAL_CALL;
use crate::rung::{Rung, usual};

const SMALLEST_ROWS: u32 = 1;
const SMALLEST_TOKENS: u32 = 8;
const RANKED_TOKENS: u32 = 384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compiler {
    Rtx,
    TensorRt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dimensions {
    pub rows: u32,
    pub tokens: u32,
}

impl Dimensions {
    #[must_use]
    pub fn written(self, tokens_input: &str, mask_input: &str) -> String {
        let Self { rows, tokens } = self;
        format!("{tokens_input}:{rows}x{tokens},{mask_input}:{rows}x{tokens}")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    pub smallest: Dimensions,
    pub optimal: Dimensions,
    pub largest: Dimensions,
}

impl Profile {
    #[must_use]
    pub fn narrowed(self, rows: u32) -> Self {
        let optimal = Dimensions { rows: self.optimal.rows.min(rows), ..self.optimal };
        Self { optimal, largest: Dimensions { rows, ..self.largest }, ..self }
    }
}

#[must_use]
pub fn fewest_tokens(longest: u32) -> u32 {
    longest.min(SMALLEST_TOKENS)
}

#[must_use]
pub fn profile(purpose: Purpose, most: Rung, compiler: Compiler) -> Profile {
    let largest = Dimensions { rows: most.rows, tokens: most.tokens };
    let smallest = Dimensions { rows: SMALLEST_ROWS, tokens: fewest_tokens(most.tokens) };
    let usual = match (compiler, purpose) {
        (Compiler::TensorRt, Purpose::Ranking) => Dimensions { rows: usual(purpose), tokens: RANKED_TOKENS },
        (Compiler::TensorRt, Purpose::Embedding) => Dimensions { rows: USUAL_CALL.rows, tokens: USUAL_CALL.tokens },
        (Compiler::Rtx, Purpose::Embedding | Purpose::Ranking) => {
            Dimensions { rows: largest.rows, tokens: USUAL_CALL.tokens }
        }
    };
    let optimal = Dimensions {
        rows: usual.rows.min(largest.rows),
        tokens: usual.tokens.min(largest.tokens).max(smallest.tokens),
    };
    Profile { smallest, optimal, largest }
}

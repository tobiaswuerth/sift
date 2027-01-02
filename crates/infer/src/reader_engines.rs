use sift_core::num::{at, thin};
use sift_model::describing_recipe::DescribingRecipe;
use sift_model::reading_recipe::ReadingRecipe;
use sift_model::rung::Rung;

use crate::rounding::Shapes;

const USUAL_PROMPT_ROWS: u32 = 8;
pub const READING_RUNGS: [u32; 4] = [1, 2, 4, USUAL_PROMPT_ROWS];
pub const READING_ROWS: u32 = 16;
pub const READING_ROOM: u32 = 16;
pub const READING_PICTURES: u32 = 4;
pub const PROMPT_WORDS: u32 = 64;
const USUAL_DESCRIBED_ROWS: u32 = 2;
pub const DESCRIBING_RUNGS: [u32; 2] = [1, USUAL_DESCRIBED_ROWS];
pub const DESCRIBING_ROWS: u32 = 2;
pub const DESCRIBING_PICTURES: u32 = 1;
pub const DESCRIBED_MOST: u32 = 1024;
const STRIPS_TOGETHER: u32 = 16;
pub(crate) const LINE_RUNG: Rung = Rung { rows: STRIPS_TOGETHER, tokens: 8192 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnginePart {
    Sight,
    Prompt,
    Step,
    Fold,
    Stack,
    Seat,
}

pub const ENGINE_PARTS: [EnginePart; 6] =
    [EnginePart::Sight, EnginePart::Prompt, EnginePart::Step, EnginePart::Fold, EnginePart::Stack, EnginePart::Seat];

impl EnginePart {
    #[must_use]
    pub const fn folder(self) -> &'static str {
        match self {
            Self::Sight => "sight",
            Self::Prompt => "prompt",
            Self::Step => "step",
            Self::Fold => "fold",
            Self::Stack => "stack",
            Self::Seat => "seat",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReaderBoxes {
    pub rows: u32,
    pub prompt_rows: u32,
    pub prompt: u32,
    pub held: u32,
    pub room: u32,
    pub pictures: u32,
    pub patches: u32,
    pub block: u32,
}

impl ReaderBoxes {
    #[must_use]
    pub fn of(recipe: &ReadingRecipe, prompt_rows: u32) -> Self {
        let patch = recipe.patch.saturating_mul(recipe.patch).max(1);
        let block = recipe.merge.saturating_mul(recipe.merge).max(1);
        let patches = recipe.most_pixels.div_euclid(patch).max(block);
        let prompt = patches.div_euclid(block).saturating_add(PROMPT_WORDS);
        Self {
            rows: READING_ROWS,
            prompt_rows,
            prompt,
            held: prompt.saturating_add(recipe.most_words),
            room: READING_ROOM,
            pictures: READING_PICTURES,
            patches,
            block,
        }
    }

    #[must_use]
    pub fn describing(recipe: &DescribingRecipe, prompt_rows: u32) -> Self {
        let side = recipe.longest.div_ceil(recipe.patch.saturating_mul(recipe.merge).max(1));
        let block = recipe.merge.saturating_mul(recipe.merge).max(1);
        let blocks = side.saturating_mul(side);
        let prompt = blocks.saturating_add(side).saturating_add(PROMPT_WORDS);
        Self {
            rows: DESCRIBING_ROWS,
            prompt_rows,
            prompt,
            held: prompt.saturating_add(recipe.most_words.min(DESCRIBED_MOST)),
            room: READING_ROOM,
            pictures: DESCRIBING_PICTURES,
            patches: blocks.saturating_mul(block),
            block,
        }
    }

    #[must_use]
    pub fn laddered(self) -> Self {
        let tokens = |tokens: u32| thin(Shapes::Laddered.tokens(at(tokens)));
        let longer = |held: u32| tokens(held.saturating_add(1));
        let prompt = longer(tokens(self.prompt));
        let patches = thin(Shapes::Laddered.patches(at(self.patches)));
        Self { prompt, held: longer(self.held).max(prompt), patches, ..self }
    }

    #[must_use]
    pub const fn rung(&self) -> Rung {
        Rung { rows: self.prompt_rows, tokens: self.prompt }
    }
}

#[must_use]
pub fn rows_among(rungs: &[u32], asked: Option<u32>) -> Option<u32> {
    asked.map_or_else(|| rungs.last().copied(), |rows| rungs.contains(&rows).then_some(rows))
}

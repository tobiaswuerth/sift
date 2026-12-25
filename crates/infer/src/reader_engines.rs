use sift_model::reading_recipe::ReadingRecipe;
use sift_model::rung::Rung;

const USUAL_PROMPT_ROWS: u32 = 8;
pub const READING_RUNGS: [u32; 4] = [1, 2, 4, USUAL_PROMPT_ROWS];
pub const READING_ROWS: u32 = 64;
pub const READING_ROOM: u32 = 16;
pub const READING_PICTURES: u32 = 4;
pub const PROMPT_WORDS: u32 = 64;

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
    pub const fn rung(&self) -> Rung {
        Rung { rows: self.prompt_rows, tokens: self.prompt }
    }
}

#[must_use]
pub fn reading_rows(asked: Option<u32>) -> Option<u32> {
    asked.map_or(Some(USUAL_PROMPT_ROWS), |rows| READING_RUNGS.contains(&rows).then_some(rows))
}

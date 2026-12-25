use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;

use crate::prompting::{PLACE_NUMBERS, PromptRow};

pub const DESCRIBED_WORDS: usize = 28;
const DESCRIBER_OPENING: &str = "<|im_start|>system<|im_end|>\n<|im_start|>user\n";
const DESCRIBER_CLOSING: &str = "grounding\n<|im_end|>\n<|im_start|>assistant\n";
const PICTURE_PART: &str = "<|image_pad|>";
const ROW_END: &str = "<|vision_pad|>";
const LAST_ROW_END: &str = "<|vision_end|>";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DescriberPrompt {
    opening: Vec<i64>,
    closing: Vec<i64>,
    picture: i64,
    row_end: i64,
    last_row_end: i64,
}

fn far(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

impl DescriberPrompt {
    pub fn of(tokens: &Tokens) -> Result<Self, Unfit> {
        let known = |token: &str| {
            let missing =
                || Unfit::Tokens(format!("lacks the token `{token}`, which a describing model's prompt needs"));
            tokens.id_of(token).map(i64::from).ok_or_else(missing)
        };
        let ids = |text: &str| tokens.plain_ids(text).map(|ids| ids.into_iter().map(i64::from).collect::<Vec<i64>>());
        Ok(Self {
            opening: ids(DESCRIBER_OPENING)?,
            closing: ids(DESCRIBER_CLOSING)?,
            picture: known(PICTURE_PART)?,
            row_end: known(ROW_END)?,
            last_row_end: known(LAST_ROW_END)?,
        })
    }

    #[must_use]
    pub fn row(&self, blocks: [usize; 2]) -> PromptRow {
        let [rows, columns] = blocks;
        let mut ids = self.opening.clone();
        let mut pictured = vec![0; ids.len()];
        for row in 0..rows {
            ids.extend(std::iter::repeat_n(self.picture, columns));
            pictured.extend(std::iter::repeat_n(1, columns));
            ids.push(if row.saturating_add(1) == rows { self.last_row_end } else { self.row_end });
            pictured.push(0);
        }
        ids.extend(&self.closing);
        pictured.resize(ids.len(), 0);
        let next = far(ids.len());
        PromptRow { ids, pictured, places: (0..next).map(|place| [place; PLACE_NUMBERS]).collect(), next }
    }
}

#[must_use]
pub fn laid_by_row(features: &[f32], columns: usize, hidden: usize) -> Vec<f32> {
    let mut laid = Vec::with_capacity(features.len());
    for row in features.chunks(columns.saturating_mul(hidden).max(1)) {
        if !laid.is_empty() {
            laid.extend(std::iter::repeat_n(0.0, hidden));
        }
        laid.extend(row);
    }
    laid
}

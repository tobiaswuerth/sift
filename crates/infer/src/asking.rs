use sift_core::num::thin;
use sift_model::describing_package::DescribingPackage;
use sift_model::reading_package::ReadingReference;
use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;
use sift_proto::page::Picture;

use crate::describing::{DESCRIBED_WORDS, DescriberPrompt, laid_by_row};
use crate::fitting::{PixelBounds, edged, fitted, resampled};
use crate::patches::raster;
use crate::prompting::{PromptRow, ReaderPrompt, ReadingAsk, end_token};
use crate::session::Breakdown;

pub const REFERENCE_WORDS: usize = 16;
const DESCRIBER_ENDS: [&str; 2] = ["<|im_end|>", "<|endoftext|>"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureSizing {
    Within(PixelBounds),
    Edged(usize),
}

impl PictureSizing {
    #[must_use]
    pub fn sides(self, height: usize, width: usize, block: usize) -> Option<[usize; 2]> {
        match self {
            Self::Within(bounds) => fitted(height, width, block, bounds),
            Self::Edged(longest) => edged(height, width, block, longest),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CropFitter {
    pub block: usize,
    pub sizing: PictureSizing,
}

impl CropFitter {
    pub fn fitted(self, crop: Picture) -> Result<Picture, Breakdown> {
        let sides = |height: usize, width: usize| self.sizing.sides(height, width, self.block);
        let given = raster(&crop);
        let wanted = sides(given.height, given.width)
            .filter(|[height, width]| sides(*height, *width) == Some([*height, *width]));
        let Some([height, width]) = wanted else { return Ok(crop) };
        let made = Picture::new(thin(width), thin(height), resampled(&given, height, width));
        made.map_err(|_damaged| Breakdown::Picture { width, height })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SeatPrompts {
    Reader,
    Describer(DescriberPrompt),
}

fn end_of(tokens: &Tokens, word: &str) -> Result<i64, Unfit> {
    let missing = || Unfit::Tokens(format!("lacks the token `{word}`, at which a describing model ends"));
    tokens.id_of(word).map(i64::from).ok_or_else(missing)
}

impl SeatPrompts {
    pub fn row(&self, tokens: &Tokens, ask: ReadingAsk, blocks: [usize; 2]) -> Result<PromptRow, Unfit> {
        match self {
            Self::Reader => Ok(ReaderPrompt::of(tokens, ask)?.row(blocks)),
            Self::Describer(prompt) => Ok(prompt.row(blocks)),
        }
    }

    pub fn ends(&self, tokens: &Tokens) -> Result<Vec<i64>, Unfit> {
        match self {
            Self::Reader => Ok(vec![end_token(tokens)?]),
            Self::Describer(_) => DESCRIBER_ENDS.iter().map(|end| end_of(tokens, end)).collect(),
        }
    }

    #[must_use]
    pub fn shown(&self, reference: &ReadingReference) -> Vec<u8> {
        match self {
            Self::Reader => reference.pixels(),
            Self::Describer(_) => DescribingPackage::picture().pixels,
        }
    }

    #[must_use]
    pub const fn reference_words(&self) -> usize {
        match self {
            Self::Reader => REFERENCE_WORDS,
            Self::Describer(_) => DESCRIBED_WORDS,
        }
    }

    #[must_use]
    pub fn laid(&self, features: Vec<f32>, columns: usize, hidden: usize) -> Vec<f32> {
        match self {
            Self::Reader => features,
            Self::Describer(_) => laid_by_row(&features, columns, hidden),
        }
    }
}

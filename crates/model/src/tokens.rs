use sift_core::num::at;
use tokenizers::{Tokenizer, TruncationDirection, TruncationParams};

use crate::unfit::{Unfit, piece};

pub(crate) const MOST_TOKENIZER: u64 = 64 << 20;

pub struct Tokens {
    inner: Tokenizer,
}

impl Tokens {
    pub fn load(bytes: &[u8], most: u32) -> Result<Self, Unfit> {
        let mut inner = Tokenizer::from_bytes(bytes).map_err(unfit)?;
        if inner.get_truncation().is_some_and(|cut| cut.direction == TruncationDirection::Left) {
            return Err(unfit(
                "it keeps the end of a text that is too long, where sift keeps the beginning: use another model",
            ));
        }
        inner.with_padding(None);
        let truncation = TruncationParams { max_length: at(most), ..TruncationParams::default() };
        inner.with_truncation(Some(truncation)).map_err(unfit)?;
        Ok(Self { inner })
    }

    #[must_use]
    pub fn highest(&self) -> Option<u32> {
        self.inner.get_vocab(true).into_values().max()
    }

    #[must_use]
    pub fn token_beyond(&self, rows: u32) -> Option<String> {
        let id = self.highest().filter(|id| *id >= rows)?;
        Some(format!("knows the token {id}, which the model's table of {rows} rows lacks"))
    }

    pub fn ids(&self, text: &str) -> Result<Vec<u32>, Unfit> {
        let encoded = self.inner.encode(text, true).map_err(unfit)?;
        Ok(encoded.get_ids().to_vec())
    }

    pub fn plain_ids(&self, text: &str) -> Result<Vec<u32>, Unfit> {
        let encoded = self.inner.encode(text, false).map_err(unfit)?;
        Ok(encoded.get_ids().to_vec())
    }

    #[must_use]
    pub fn id_of(&self, token: &str) -> Option<u32> {
        self.inner.token_to_id(token)
    }

    pub fn text(&self, ids: &[u32]) -> Result<String, Unfit> {
        self.inner.decode(ids, true).map_err(unfit)
    }

    pub fn pair(&self, first: &str, second: &str) -> Result<Vec<u32>, Unfit> {
        let encoded = self.inner.encode((first, second), true).map_err(unfit)?;
        Ok(encoded.get_ids().to_vec())
    }
}

fn unfit(error: impl std::fmt::Display) -> Unfit {
    Unfit::Tokens(piece(&error.to_string()))
}

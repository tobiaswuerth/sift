use sift_core::num::at;
use tokenizers::{Tokenizer, TruncationParams};

use crate::unfit::Unfit;

pub struct Tokens {
    inner: Tokenizer,
}

impl Tokens {
    pub fn load(bytes: &[u8], most: u32) -> Result<Self, Unfit> {
        let mut inner = Tokenizer::from_bytes(bytes).map_err(unfit)?;
        inner.with_padding(None);
        let truncation = TruncationParams { max_length: at(most), ..TruncationParams::default() };
        inner.with_truncation(Some(truncation)).map_err(unfit)?;
        Ok(Self { inner })
    }

    #[must_use]
    pub fn highest(&self) -> Option<u32> {
        self.inner.get_vocab(true).into_values().max()
    }

    pub fn ids(&self, text: &str) -> Result<Vec<u32>, Unfit> {
        let encoded = self.inner.encode(text, true).map_err(unfit)?;
        Ok(encoded.get_ids().to_vec())
    }

    pub fn pair(&self, first: &str, second: &str) -> Result<Vec<u32>, Unfit> {
        let encoded = self.inner.encode((first, second), true).map_err(unfit)?;
        Ok(encoded.get_ids().to_vec())
    }
}

fn unfit(error: impl std::fmt::Display) -> Unfit {
    Unfit::Tokens(error.to_string())
}

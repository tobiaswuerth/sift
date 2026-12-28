use sift_model::package::PackageWords;
use sift_model::tokens::Tokens;
use sift_model::unfit::Unfit;

use crate::fault::WorkerFault;
use crate::role::{ModelTold, TextRole};

pub struct RowWords {
    tokens: Tokens,
    query: String,
    passage: String,
    told: ModelTold,
}

fn unfit(cause: &Unfit) -> WorkerFault {
    WorkerFault::Refused(cause.to_string())
}

impl RowWords {
    pub fn load(words: &PackageWords) -> Result<Self, WorkerFault> {
        let formula = words.formula();
        let longest = formula.longest_row();
        let tokens = Tokens::load(words.tokenizer(), longest).map_err(|cause| unfit(&cause))?;
        let told = ModelTold { package: words.name(), width: formula.width, longest };
        Ok(Self { tokens, query: formula.query.clone(), passage: formula.passage.clone(), told })
    }

    #[must_use]
    pub const fn told(&self) -> ModelTold {
        self.told
    }

    pub fn tokens(&self, text: &str, role: TextRole) -> Result<Vec<u32>, WorkerFault> {
        let prompt = match role {
            TextRole::Query => &self.query,
            TextRole::Passage => &self.passage,
        };
        self.tokens.ids(&format!("{prompt}{text}")).map_err(|cause| unfit(&cause))
    }

    pub fn pair(&self, query: &str, passage: &str) -> Result<Vec<u32>, WorkerFault> {
        self.tokens.pair(query, passage).map_err(|cause| unfit(&cause))
    }
}

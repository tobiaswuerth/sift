use std::fmt;

use sift_store::failure::Failure;

const REBUILD: &str = "build the package again with the packer";
const WHOLE_MODEL: &str = "name a folder holding a whole model";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unfit {
    Unreadable(Failure),
    Config(String),
    Family(String),
    Tokens(String),
    Extra { name: &'static str, reason: String },
    Module(String),
    Part { file: String, what: String },
    Outside(String),
    Name(String),
    Altered { named: String, found: String },
}

impl Unfit {
    #[must_use]
    pub fn part(file: &str, what: impl Into<String>) -> Self {
        Self::Part { file: file.to_owned(), what: what.into() }
    }
}

impl fmt::Display for Unfit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(failure) => failure.fmt(formatter),
            Self::Config(what) => write!(formatter, "the model's config.json {what}: {WHOLE_MODEL}"),
            Self::Family(named) => write!(
                formatter,
                "models of the kind `{named}` cannot be run: use a qwen3, modernbert, bert or xlm-roberta model"
            ),
            Self::Tokens(reason) => write!(formatter, "the model's tokenizer.json cannot be used: {reason}"),
            Self::Extra { name, reason } => {
                write!(formatter, "the model's {name} is not JSON ({reason}): {WHOLE_MODEL}")
            }
            Self::Module(named) => write!(
                formatter,
                "the model's modules.json names the step `{named}`, which cannot be run: use a model of a \
                 transformer, a pooling and at most a normalizing step"
            ),
            Self::Part { file, what } => {
                write!(formatter, "the package file `{file}` cannot be used, as it {what}: {REBUILD}")
            }
            Self::Outside(name) => write!(
                formatter,
                "the package's package.json names the file `{name}`, which does not lie inside the package \
                 folder: name files by a relative path of the folder"
            ),
            Self::Name(named) => write!(
                formatter,
                "the package folder `{named}` is not named by the hash of its contents: name it by the 64 hex \
                 digits that the packer reports"
            ),
            Self::Altered { named, found } => write!(
                formatter,
                "the package folder is named {named} but its contents hash to {found}: it was changed or damaged \
                 after it was built, so fetch or build it again"
            ),
        }
    }
}

impl std::error::Error for Unfit {}

impl From<Failure> for Unfit {
    fn from(failure: Failure) -> Self {
        Self::Unreadable(failure)
    }
}

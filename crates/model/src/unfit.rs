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
    Unlisted { name: String, kind: &'static str, known: String },
    WrongKind { name: String, wanted: &'static str, found: &'static str },
    Entry { name: String, what: String },
}

impl Unfit {
    #[must_use]
    pub fn part(file: &str, what: impl Into<String>) -> Self {
        Self::Part { file: file.to_owned(), what: what.into() }
    }

    fn reading(&self, formatter: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
        match self {
            Self::Unreadable(failure) => Some(write!(formatter, "{failure}")),
            Self::Config(what) => Some(write!(formatter, "the model's config.json {what}: {WHOLE_MODEL}")),
            Self::Family(named) => Some(write!(
                formatter,
                "models of the kind `{named}` cannot be run: use a qwen3, modernbert, bert or xlm-roberta model"
            )),
            Self::Tokens(reason) => Some(write!(formatter, "the model's tokenizer.json cannot be used: {reason}")),
            Self::Extra { name, reason } => {
                Some(write!(formatter, "the model's {name} is not JSON ({reason}): {WHOLE_MODEL}"))
            }
            Self::Module(named) => Some(write!(
                formatter,
                "the model's modules.json names the step `{named}`, which cannot be run: use a model of a \
                 transformer, a pooling and at most a normalizing step"
            )),
            Self::Part { .. }
            | Self::Outside(_)
            | Self::Name(_)
            | Self::Altered { .. }
            | Self::Unlisted { .. }
            | Self::WrongKind { .. }
            | Self::Entry { .. } => None,
        }
    }

    fn packaging(&self, formatter: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
        match self {
            Self::Part { file, what } => {
                Some(write!(formatter, "the package file `{file}` cannot be used, as it {what}: {REBUILD}"))
            }
            Self::Outside(name) => Some(write!(
                formatter,
                "the package's package.json names the file `{name}`, which does not lie inside the package \
                 folder: name files by a relative path of the folder"
            )),
            Self::Name(named) => Some(write!(
                formatter,
                "the package folder `{named}` is not named by the hash of its contents: name it by the 64 hex \
                 digits that the packer reports"
            )),
            Self::Altered { named, found } => Some(write!(
                formatter,
                "the package folder is named {named} but its contents hash to {found}: it was changed or damaged \
                 after it was built, so fetch or build it again"
            )),
            Self::Unreadable(_)
            | Self::Config(_)
            | Self::Family(_)
            | Self::Tokens(_)
            | Self::Extra { .. }
            | Self::Module(_)
            | Self::Unlisted { .. }
            | Self::WrongKind { .. }
            | Self::Entry { .. } => None,
        }
    }

    fn offering(&self, formatter: &mut fmt::Formatter<'_>) -> Option<fmt::Result> {
        match self {
            Self::Unlisted { name, kind, known } => {
                Some(write!(formatter, "sift provides no {kind} package named `{name}`: {known}"))
            }
            Self::WrongKind { name, wanted, found } => Some(write!(
                formatter,
                "the package `{name}` is {} {found} package, not {} {wanted} package: ask for the {found} package",
                article(found),
                article(wanted)
            )),
            Self::Entry { name, what } => {
                Some(write!(formatter, "the provided package `{name}` is not well formed: {what}"))
            }
            Self::Unreadable(_)
            | Self::Config(_)
            | Self::Family(_)
            | Self::Tokens(_)
            | Self::Extra { .. }
            | Self::Module(_)
            | Self::Part { .. }
            | Self::Outside(_)
            | Self::Name(_)
            | Self::Altered { .. } => None,
        }
    }
}

impl fmt::Display for Unfit {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let read = self.reading(formatter);
        let packed = self.packaging(formatter);
        let offered = self.offering(formatter);
        read.or(packed).or(offered).unwrap_or(Ok(()))
    }
}

impl std::error::Error for Unfit {}

impl From<Failure> for Unfit {
    fn from(failure: Failure) -> Self {
        Self::Unreadable(failure)
    }
}

fn article(kind: &str) -> &'static str {
    if kind == "embedding" { "an" } else { "a" }
}

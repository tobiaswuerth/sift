use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Missing(PathBuf),
    Exists(PathBuf),
    Owned(PathBuf),
    Late(PathBuf),
    Damaged(PathBuf),
    Refused { path: PathBuf, reason: String },
}

impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(formatter, "{} is missing", path.display()),
            Self::Exists(path) => write!(formatter, "{} exists already", path.display()),
            Self::Owned(path) => {
                write!(formatter, "another sift process owns the store at {}: stop it first", path.display())
            }
            Self::Late(path) => write!(formatter, "reading {} passed its deadline", path.display()),
            Self::Damaged(path) => {
                let advice = "delete the store folder and sync again, as it holds derived data only";
                write!(formatter, "{} is damaged: {advice}", path.display())
            }
            Self::Refused { path, reason } => write!(formatter, "{}: {reason}", path.display()),
        }
    }
}

impl std::error::Error for Failure {}

use std::fmt;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Missing(PathBuf),
    Exists(PathBuf),
    Owned(PathBuf),
    Late(PathBuf),
    Damaged(PathBuf),
    Denied(PathBuf),
    Barred { path: PathBuf, tries: u32 },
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
                let advice = "the next sync derives what it held anew, as a store holds derived data only";
                write!(formatter, "{} is damaged: {advice}", path.display())
            }
            Self::Denied(path) => {
                write!(
                    formatter,
                    "{} cannot be written: make its folder writable or give permission, then try again",
                    path.display()
                )
            }
            Self::Barred { path, tries } => {
                write!(
                    formatter,
                    "{} cannot be moved or removed: {tries} tries were denied, as while another program holds it open; \
                     close that program or give permission, then try again",
                    path.display()
                )
            }
            Self::Refused { path, reason } => write!(formatter, "{}: {reason}", path.display()),
        }
    }
}

impl Failure {
    #[must_use]
    pub fn unusable(&self) -> Option<&Path> {
        if let Self::Damaged(path) | Self::Missing(path) = self { Some(path) } else { None }
    }
}

impl std::error::Error for Failure {}

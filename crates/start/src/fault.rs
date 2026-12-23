use std::fmt;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFault {
    Failed(String),
    Late,
    Wordy { most: usize },
    Unsought { folder: PathBuf, parting: &'static str },
}

impl From<std::io::Error> for StartFault {
    fn from(error: std::io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

impl fmt::Display for StartFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(reason) => shown.write_str(reason),
            Self::Late => shown.write_str("it did not end in time"),
            Self::Wordy { most } => write!(shown, "it said more than {most} bytes"),
            Self::Unsought { folder, parting } => write!(
                shown,
                "the system searches no folder for libraries whose name holds `{parting}`, as {} does: put it elsewhere",
                folder.display()
            ),
        }
    }
}

impl std::error::Error for StartFault {}

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartFault {
    Failed(String),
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
        }
    }
}

impl std::error::Error for StartFault {}

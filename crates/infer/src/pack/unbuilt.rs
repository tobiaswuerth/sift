use std::fmt;
use std::path::PathBuf;

#[derive(Debug)]
pub enum BuilderFault {
    Missing(PathBuf),
    Unstarted { program: String, cause: String },
    Late(String),
    Failed { program: String, code: Option<i32>, said: String },
    Unreported { program: String, missing: String },
}

impl fmt::Display for BuilderFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(path) => write!(shown, "the builder wrote no engine file at {}", path.display()),
            Self::Unstarted { program, cause } => write!(shown, "the builder `{program}` could not run: {cause}"),
            Self::Late(program) => {
                write!(shown, "the builder `{program}` did not finish within its deadline: it was ended")
            }
            Self::Failed { program, code, said } => {
                let ended = code.map_or_else(
                    || String::from("ended without an exit code"),
                    |code| format!("failed with exit code {code}"),
                );
                let after = if said.is_empty() { "" } else { ": " };
                write!(shown, "the builder `{program}` {ended}{after}{said}")
            }
            Self::Unreported { program, missing } => {
                write!(shown, "the builder `{program}` did not report {missing}")
            }
        }
    }
}

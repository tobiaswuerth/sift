use std::fmt;
use std::path::PathBuf;

#[derive(Debug)]
pub enum BuilderFault {
    Missing(PathBuf),
    Unstarted { program: String, cause: String },
    Late(String),
    Wordy { program: String, most: usize },
    Failed { program: String, code: Option<i32>, said: String },
    Unreported { program: String, missing: String },
    Rungless { asked: u32, offered: String },
    Engineless,
}

impl fmt::Display for BuilderFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Engineless => write!(
                shown,
                "a line model runs on the processor and needs no engine: build one for the reader's package and for \
                 the layout model's"
            ),
            Self::Missing(path) => write!(shown, "the builder wrote no engine file at {}", path.display()),
            Self::Unstarted { program, cause } => write!(shown, "the builder `{program}` could not run: {cause}"),
            Self::Late(program) => {
                write!(shown, "the builder `{program}` did not finish within its deadline: it was ended")
            }
            Self::Wordy { program, most } => {
                write!(shown, "the builder `{program}` said more than {most} bytes: it was ended")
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
            Self::Rungless { asked, offered } => {
                write!(
                    shown,
                    "an engine of {asked} rows is no size sift builds for this model: choose one of {offered}"
                )
            }
        }
    }
}

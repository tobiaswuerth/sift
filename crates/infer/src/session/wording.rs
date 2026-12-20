use std::fmt;
use std::path::Path;

use crate::session::{Breakdown, Course, EngineRefusal, Rejection, Session};

impl fmt::Display for Course {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        shown.write_str(match self {
            Self::Context => "context",
            Self::Rtx => "rtx",
            Self::Cpu => "cpu",
        })
    }
}

impl fmt::Display for Rejection {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(shown, "{}: {}", self.course, self.failure)
    }
}

impl fmt::Display for EngineRefusal {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(shown, "{}: {}", self.path.display(), self.failure)
    }
}

impl fmt::Display for Breakdown {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Library { path, cause } => {
                write!(shown, "the runtime library {} cannot be loaded: {cause}", path.display())
            }
            Self::Runtime(cause) => write!(shown, "the runtime failed: {cause}"),
            Self::Empty => write!(shown, "a row holds no token: every row needs at least one"),
            Self::Shape(found) => write!(shown, "the graph answered a shape sift cannot read: {found}"),
            Self::Reference { cosine, bound } => {
                write!(shown, "the reference check found cosine {cosine:.4}, below the required {bound:.4}")
            }
            Self::Number => write!(shown, "the graph answered a value that is not a number"),
            Self::Long { tokens, most } => {
                write!(shown, "a row holds {tokens} tokens, more than the recipe's {most}: cut it to most_tokens")
            }
            Self::Engines { folder, refused } => write!(shown, "{}", engines_said(folder, refused)),
            Self::Unavailable(rejected) => write!(shown, "no route could run the package: {}", joined(rejected)),
            Self::Unranked => shown.write_str("this model embeds and does not rank"),
        }
    }
}

impl fmt::Display for Session {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(shown, "{}", self.course())
    }
}

fn engines_said(folder: &Path, refused: &[EngineRefusal]) -> String {
    if refused.is_empty() {
        return format!("no engine context lies under {}", folder.display());
    }
    format!("every engine context under {} was refused: {}", folder.display(), joined(refused))
}

fn joined<T: fmt::Display>(items: &[T]) -> String {
    items.iter().map(ToString::to_string).collect::<Vec<String>>().join("; ")
}

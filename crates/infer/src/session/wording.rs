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
        write_request(self, shown)?;
        write_answer(self, shown)?;
        write_load(self, shown)
    }
}

fn write_request(breakdown: &Breakdown, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    match breakdown {
        Breakdown::Empty => write!(shown, "a row holds no token: every row needs at least one"),
        Breakdown::Long { tokens, most } => {
            write!(shown, "a row holds {tokens} tokens, more than the recipe's {most}: cut it to most_tokens")
        }
        Breakdown::Unknown { id, known } => {
            write!(shown, "a row holds the token {id}, but the model knows only {known}: use its own tokenizer")
        }
        Breakdown::Unranked => shown.write_str("this model embeds and does not rank"),
        Breakdown::Library { .. }
        | Breakdown::Runtime(_)
        | Breakdown::Shape(_)
        | Breakdown::Reference { .. }
        | Breakdown::Score { .. }
        | Breakdown::Number
        | Breakdown::Length
        | Breakdown::Engines { .. }
        | Breakdown::Unavailable(_) => Ok(()),
    }
}

fn write_answer(breakdown: &Breakdown, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    match breakdown {
        Breakdown::Runtime(cause) => write!(shown, "the runtime failed: {cause}"),
        Breakdown::Shape(found) => write!(shown, "the graph answered a shape sift cannot read: {found}"),
        Breakdown::Number => write!(shown, "the graph answered a value that is not a number"),
        Breakdown::Length => write!(shown, "the graph answered a vector that is not of length one"),
        Breakdown::Reference { cosine, bound } => {
            write!(shown, "the reference check found cosine {cosine:.4}, below the required {bound:.4}")
        }
        Breakdown::Score { gap, bound } => {
            write!(shown, "the reference check found a score {gap:.4} off, more than the allowed {bound:.4}")
        }
        Breakdown::Library { .. }
        | Breakdown::Empty
        | Breakdown::Long { .. }
        | Breakdown::Unknown { .. }
        | Breakdown::Engines { .. }
        | Breakdown::Unavailable(_)
        | Breakdown::Unranked => Ok(()),
    }
}

fn write_load(breakdown: &Breakdown, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    match breakdown {
        Breakdown::Library { path, cause } => {
            write!(shown, "the runtime library {} cannot be loaded: {cause}", path.display())
        }
        Breakdown::Engines { folder, refused } => write!(shown, "{}", engines_said(folder, refused)),
        Breakdown::Unavailable(rejected) => write!(shown, "no route could run the package: {}", joined(rejected)),
        Breakdown::Runtime(_)
        | Breakdown::Empty
        | Breakdown::Shape(_)
        | Breakdown::Reference { .. }
        | Breakdown::Score { .. }
        | Breakdown::Number
        | Breakdown::Length
        | Breakdown::Long { .. }
        | Breakdown::Unknown { .. }
        | Breakdown::Unranked => Ok(()),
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

use std::fmt;
use std::path::Path;

use sift_model::gpu::Misfit;

use crate::session::seating::SeatFault;
use crate::session::{Breakdown, EngineRefusal};

const BUILDS_ENGINES: &str =
    "`sift reader FOLDER` builds the engines of a reading folder, `sift-model engine` that of one package";

impl fmt::Display for SeatFault {
    fn fmt(&self, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Full { came, free } => write!(shown, "the reader was given {came} regions for {free} free seats"),
            Self::Midway { at } => {
                write!(
                    shown,
                    "the reader's rows were to be seated anew after {at} steps, between two joins of its words"
                )
            }
            Self::Unfolded { room } => {
                write!(
                    shown,
                    "the reader was to write on while its {room} newest words were not joined to the older ones"
                )
            }
        }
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
        Breakdown::Picture { width, height } => {
            let size = format!("{width} by {height} pixels");
            write!(
                shown,
                "a picture of {size} is empty or more than 200 times as long as wide: the reader cannot take it"
            )
        }
        Breakdown::Unranked => shown.write_str("this model embeds and does not rank"),
        Breakdown::Unembedded => shown.write_str("this model ranks and does not embed"),
        Breakdown::Overdue => shown.write_str(
            "the time given to this call passed while the model worked on it: ask again, ask for less, or give it more \
             time",
        ),
        Breakdown::Library { .. }
        | Breakdown::Runtime(_)
        | Breakdown::Shape(_)
        | Breakdown::Reference { .. }
        | Breakdown::Score { .. }
        | Breakdown::Number
        | Breakdown::Length
        | Breakdown::Misread { .. }
        | Breakdown::Mislaid { .. }
        | Breakdown::Seating(_)
        | Breakdown::Unprepared(_)
        | Breakdown::Engines { .. }
        | Breakdown::Unrecorded(_)
        | Breakdown::Roomless(_) => Ok(()),
    }
}

fn write_answer(breakdown: &Breakdown, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    match breakdown {
        Breakdown::Runtime(cause) => write!(shown, "the runtime failed: {cause}"),
        Breakdown::Shape(found) => write!(shown, "the graph answered a shape sift cannot read: {found}"),
        Breakdown::Number => write!(shown, "the graph answered a value that is not a number"),
        Breakdown::Misread { word } => {
            write!(shown, "the reference check failed at place {word} of what the reader writes")
        }
        Breakdown::Mislaid { place } => {
            write!(shown, "the reference check failed at box {place} of what the layout model finds")
        }
        Breakdown::Length => write!(shown, "the graph answered a vector that is not of length one"),
        Breakdown::Seating(fault) => write!(shown, "{fault}"),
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
        | Breakdown::Picture { .. }
        | Breakdown::Unprepared(_)
        | Breakdown::Engines { .. }
        | Breakdown::Unrecorded(_)
        | Breakdown::Roomless(_)
        | Breakdown::Unranked
        | Breakdown::Unembedded
        | Breakdown::Overdue => Ok(()),
    }
}

fn write_load(breakdown: &Breakdown, shown: &mut fmt::Formatter<'_>) -> fmt::Result {
    match breakdown {
        Breakdown::Library { path, cause } => {
            write!(shown, "the runtime library {} cannot be loaded: {cause}", path.display())
        }
        Breakdown::Engines { folder, refused } => write!(shown, "{}", engines_said(folder, refused)),
        Breakdown::Unrecorded(unfit) => write!(shown, "{unfit}"),
        Breakdown::Roomless(misfit) => write!(shown, "{misfit}"),
        Breakdown::Unprepared(lost) => write!(shown, "the reader's pictures could not be prepared: {lost}"),
        Breakdown::Runtime(_)
        | Breakdown::Empty
        | Breakdown::Shape(_)
        | Breakdown::Reference { .. }
        | Breakdown::Score { .. }
        | Breakdown::Number
        | Breakdown::Length
        | Breakdown::Misread { .. }
        | Breakdown::Mislaid { .. }
        | Breakdown::Seating(_)
        | Breakdown::Long { .. }
        | Breakdown::Unknown { .. }
        | Breakdown::Picture { .. }
        | Breakdown::Unranked
        | Breakdown::Unembedded
        | Breakdown::Overdue => Ok(()),
    }
}

fn engines_said(folder: &Path, refused: &[EngineRefusal]) -> String {
    if refused.is_empty() {
        return format!("no engine lies under {}: {BUILDS_ENGINES}", folder.display());
    }
    if let Some(smallest) = tightest(refused) {
        return format!("no engine under {} fits this GPU now: of the smallest one, {smallest}", folder.display());
    }
    let listed: Vec<String> = refused.iter().map(|refusal| refusal_said(folder, refusal)).collect();
    format!("every engine context under {} was refused: {}", folder.display(), listed.join("; "))
}

pub(super) fn refusal_said(folder: &Path, refusal: &EngineRefusal) -> String {
    let named = refusal.path.strip_prefix(folder).unwrap_or(&refusal.path);
    format!("{}: {}", named.display(), refusal.failure)
}

const fn room_needed(refusal: &EngineRefusal) -> Option<u64> {
    let Breakdown::Roomless(Misfit::Room { needs, .. }) = &refusal.failure else { return None };
    Some(*needs)
}

fn tightest(refused: &[EngineRefusal]) -> Option<&Breakdown> {
    let rooms = refused.iter().map(|refusal| Some((room_needed(refusal)?, &refusal.failure)));
    rooms.collect::<Option<Vec<_>>>()?.into_iter().min_by_key(|(needs, _)| *needs).map(|(_, failure)| failure)
}

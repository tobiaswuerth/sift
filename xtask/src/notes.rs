use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};

use crate::files::entries;
use crate::guard_folder::GuardFolder;
use crate::seal::hashed_whole;
use crate::states::{Look, parsed, there, written};
use crate::turns::Clock;

const CALLS: &str = "calls";
pub const NOTE_KEPT: Duration = Duration::from_hours(24);
pub const UNREADABLE_NOTE: &str = "what the guard noted before this call cannot be read";
pub const NOTE_GONE: &str = "what the guard noted before this call is gone";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    Reviewer,
    Agent,
}

impl Caller {
    const fn lead(self) -> &'static str {
        match self {
            Self::Reviewer => "reviewer-",
            Self::Agent => "agent-",
        }
    }
}

pub struct Note<'a> {
    pub folder: &'a GuardFolder,
    pub caller: Caller,
    pub id: &'a str,
}

impl Note<'_> {
    fn file(&self) -> PathBuf {
        self.folder.file(CALLS).join(format!("{}{}", self.caller.lead(), hashed_whole(self.id.as_bytes())))
    }

    pub fn write(&self, look: &Look, clock: &dyn Clock) -> io::Result<()> {
        sweep(self.folder, clock)?;
        let file = self.file();
        fs::create_dir_all(file.parent().unwrap_or(&file))?;
        fs::write(file, written(look))
    }

    pub fn read(&self) -> io::Result<Option<Look>> {
        let Some(text) = there(fs::read_to_string(self.file()))? else { return Ok(None) };
        parsed(&text).filter(|look| !look.is_empty()).map(Some).ok_or_else(|| io::Error::other(UNREADABLE_NOTE))
    }

    pub fn remove(&self) -> io::Result<()> {
        there(fs::remove_file(self.file())).map(|_gone| ())
    }
}

fn sweep(folder: &GuardFolder, clock: &dyn Clock) -> io::Result<()> {
    for entry in entries(&folder.file(CALLS))? {
        lapse(&entry, NOTE_KEPT, clock)?;
    }
    Ok(())
}

pub fn lapse(entry: &fs::DirEntry, kept: Duration, clock: &dyn Clock) -> io::Result<()> {
    let Some(met) = there(entry.metadata())? else { return Ok(()) };
    let written = met.modified()?.duration_since(UNIX_EPOCH).unwrap_or_default();
    if clock.now().saturating_sub(written) > kept {
        let _gone = there(fs::remove_file(entry.path()))?;
    }
    Ok(())
}

pub fn reviewer_works(folder: &GuardFolder) -> io::Result<bool> {
    let lead = Caller::Reviewer.lead();
    Ok(entries(&folder.file(CALLS))?.iter().any(|entry| entry.file_name().to_string_lossy().starts_with(lead)))
}

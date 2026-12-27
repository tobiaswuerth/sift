use std::path::{Path, PathBuf, absolute};

use sift_engine::fault::Fault;
use sift_engine::home::{Home, Standing, standing};
use sift_model::gpu::gigabytes;

use crate::arguments::SetupArguments;
use crate::home::{Abode, check_unicode, home_ready, quoted};
use crate::setup::console::Console;

const NAMED_TWICE: &str = "--data says where sift keeps its data from now on, and --home or SIFT4_HOME names the folder \
                           of this call: give one of the two";
const UNEXPANDED: &str = "`~` stands for your own folder in a shell alone: write the folder out";
const WHAT_LIES_THERE: &str = "Its settings, its models and what it builds from your files.";

pub type Housing<'a> = &'a dyn Fn(&Path) -> Home;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dwelling {
    pub folder: PathBuf,
    pub noted_in: Option<PathBuf>,
    pub left: Option<String>,
}

struct UsualPlace {
    usual: PathBuf,
    noted: Result<Option<PathBuf>, Fault>,
}

pub(crate) struct Proposal {
    pub(crate) folder: PathBuf,
    pub(crate) asks: bool,
    earlier: Option<UsualPlace>,
}

pub(crate) fn free(home: &Home) -> Result<u64, Fault> {
    let there = home.folder.ancestors().find(|at| at.is_dir()).unwrap_or(&home.folder);
    Ok(home.files.free(there)?)
}

fn habitable(housing: Housing<'_>, written: &Path) -> Result<PathBuf, Fault> {
    if written.starts_with("~") {
        return Err(Fault::refused(UNEXPANDED));
    }
    let folder = absolute(written).map_err(Fault::refused)?;
    check_unicode(&folder)?;
    home_ready(&folder)?;
    housing(&folder).read()?;
    Ok(folder)
}

fn partial(written: &str) -> Fault {
    Fault::refused(format!("`{written}` is no whole path: write the folder out from the top of its disk"))
}

fn asked(console: &mut Console<'_>, housing: Housing<'_>, proposed: &Path) -> Result<PathBuf, Fault> {
    let usual = proposed.to_string_lossy().into_owned();
    let room = gigabytes(free(&housing(proposed))?);
    console.title(2, "Where should sift keep its data?")?;
    console.say(&format!("  {WHAT_LIES_THERE} {room} are free at the folder proposed."))?;
    loop {
        let written = console.ask("  The folder", &usual)?;
        let given = if written == usual { proposed } else { Path::new(&written) };
        let whole = given.has_root() || given.starts_with("~");
        match if whole { habitable(housing, given) } else { Err(partial(&written)) } {
            Ok(folder) => return Ok(folder),
            Err(fault) => console.say(&format!("  {fault}"))?,
        }
    }
}

fn proposed<'a>(
    console: &mut Console<'_>,
    usual: &'a Path,
    noted: &'a Result<Option<PathBuf>, Fault>,
) -> Result<&'a Path, Fault> {
    match noted {
        Ok(held) => Ok(held.as_deref().unwrap_or(usual)),
        Err(fault) => {
            console.say(&fault.to_string())?;
            Ok(usual)
        }
    }
}

fn tell(console: &mut Console<'_>, folder: &Path) -> Result<(), Fault> {
    console.mark(2, &format!("sift keeps its data in {}", folder.display()))
}

fn left_behind(home: &Home) -> Option<String> {
    let folder = home.folder.display();
    let counted = |found: Standing| found.fault.map_or(Ok(found.config.collections.len()), Err);
    let stays = match standing(home).map_err(|fault| fault.to_string()).and_then(counted) {
        Ok(0) => return None,
        Ok(1) => "1 collection stays".to_owned(),
        Ok(count) => format!("{count} collections stay"),
        Err(fault) => {
            return Some(format!("what lies in {folder} stays there, and its settings cannot be used: {fault}"));
        }
    };
    let back = format!("`sift setup --data {}` goes back to it", quoted(&home.folder));
    Some(format!("{stays} in {folder}, and sift looks there no more: {back}"))
}

fn part(console: &mut Console<'_>, home: &Home) -> Result<Option<String>, Fault> {
    let left = left_behind(home);
    if let Some(left) = left.as_ref().filter(|_| console.attended) {
        console.say(&format!("  {left}"))?;
    }
    Ok(left)
}

impl Proposal {
    pub(crate) fn sought(
        console: &mut Console<'_>,
        housing: Housing<'_>,
        abode: Abode,
        flags: &SetupArguments,
    ) -> Result<Self, Fault> {
        let (usual, noted) = match abode {
            Abode::Named(_) if flags.data.is_some() => return Err(Fault::refused(NAMED_TWICE)),
            Abode::Named(folder) => return Ok(Self { folder, asks: false, earlier: None }),
            Abode::Usual { usual, noted } => (usual, noted),
        };
        let asks = console.attended && !flags.defaults && flags.data.is_none();
        let folder = if let Some(written) = &flags.data {
            habitable(housing, written)?
        } else if asks {
            proposed(console, &usual, &noted)?.to_owned()
        } else {
            noted.clone()?.unwrap_or_else(|| usual.clone())
        };
        Ok(Self { folder, asks, earlier: Some(UsualPlace { usual, noted }) })
    }

    pub(crate) fn settled(self, console: &mut Console<'_>, housing: Housing<'_>) -> Result<Dwelling, Fault> {
        let Self { folder, asks, earlier } = self;
        let folder = if asks { asked(console, housing, &folder)? } else { folder };
        if !asks {
            tell(console, &folder)?;
        }
        let Some(UsualPlace { usual, noted }) = earlier else {
            return Ok(Dwelling { folder, noted_in: None, left: None });
        };
        let before = noted.as_ref().map(|held| held.as_ref().unwrap_or(&usual));
        if before == Ok(&folder) {
            return Ok(Dwelling { folder, noted_in: None, left: None });
        }
        let left = before.map_or(Ok(None), |before| part(console, &housing(before)))?;
        Ok(Dwelling { folder, noted_in: Some(usual), left })
    }
}

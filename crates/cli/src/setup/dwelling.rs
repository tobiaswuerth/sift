use std::path::{Path, PathBuf, absolute};

use sift_engine::fault::Fault;
use sift_engine::home::Home;
use sift_model::gpu::gigabytes;

use crate::arguments::SetupArguments;
use crate::home::{Abode, check_unicode, home_ready};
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
    console.title(1, "Where should sift keep its data?")?;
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
    console.mark(1, &format!("sift keeps its data in {}", folder.display()))
}

impl Dwelling {
    pub fn sought(
        console: &mut Console<'_>,
        housing: Housing<'_>,
        abode: Abode,
        flags: &SetupArguments,
    ) -> Result<Self, Fault> {
        let asks = console.attended && !flags.defaults;
        let (usual, noted) = match abode {
            Abode::Named(_) if flags.data.is_some() => return Err(Fault::refused(NAMED_TWICE)),
            Abode::Named(folder) => {
                tell(console, &folder)?;
                return Ok(Self { folder, noted_in: None });
            }
            Abode::Usual { usual, noted } => (usual, noted),
        };
        let folder = if let Some(written) = &flags.data {
            habitable(housing, written)?
        } else if asks {
            let proposed = proposed(console, &usual, &noted)?;
            asked(console, housing, proposed)?
        } else {
            noted.clone()?.unwrap_or_else(|| usual.clone())
        };
        if !asks || flags.data.is_some() {
            tell(console, &folder)?;
        }
        let kept = matches!(&noted, Ok(held) if held.as_ref().unwrap_or(&usual) == &folder);
        Ok(Self { folder, noted_in: (!kept).then_some(usual) })
    }
}

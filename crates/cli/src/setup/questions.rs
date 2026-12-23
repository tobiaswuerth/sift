use std::collections::BTreeSet;
use std::iter::once;
use std::path::{Path, PathBuf};

use sift_encode::worker::WorkerDevice;
use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_model::offered::Provided;
use sift_sync::folder::Folder;

use crate::models::{gigabytes, held};
use crate::settle::{local, shown};
use crate::setup::answers::{Answers, NamedFolder, Pick, WITHOUT, route};
use crate::setup::console::Console;
use crate::setup::plan::Findings;

const ROUTES: &str = "\nWhere should the models run?
  auto  the fastest route whose libraries lie beside sift-model, else the processor
  gpu   on a GPU alone, with its libraries beside sift-model
  cpu   on the processor alone, far slower: about three hundred times on the machine this project measures on
sift cannot bring the libraries of a GPU yet. Of those you put there, TensorRT's are the fastest, and the RTX
provider's reach about three quarters of their speed.";
const USUAL_NAME: &str = "documents";
const LONGEST_NAME: usize = 60;
const MOST_NAMES: u32 = 99;

fn proposed(folder: &Path, free: &dyn Fn(&str) -> bool) -> String {
    let leaf = folder.file_name().map_or_default(|leaf| leaf.to_string_lossy().to_ascii_lowercase());
    let plain = leaf.replace(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_', "-");
    let name: String = plain.trim_matches(['-', '_']).chars().take(LONGEST_NAME).collect();
    let base = if name.is_empty() { USUAL_NAME } else { name.as_str() };
    let numbered = (2..=MOST_NAMES).map(|number| format!("{base}-{number}"));
    once(base.to_owned()).chain(numbered).find(|proposal| free(proposal)).unwrap_or_default()
}

fn judge(findings: &Findings<'_>, found: &[NamedFolder], wanted: &NamedFolder) -> Result<(), Fault> {
    let NamedFolder { name, folder } = wanted;
    let taken = found.iter().find(|earlier| earlier.name == *name && !Folder::same(&earlier.folder, folder));
    if let Some(earlier) = taken {
        let holder = earlier.folder.display();
        return Err(Fault::Refused(format!("`{name}` is the name of {holder}: pick another name")));
    }
    findings.lacking(wanted.clone()).map(drop)
}

fn named(
    console: &mut Console<'_>,
    findings: &Findings<'_>,
    found: &[NamedFolder],
    folder: &Path,
) -> Result<NamedFolder, Fault> {
    let wanted = |name: &str| NamedFolder { name: name.to_owned(), folder: folder.to_owned() };
    let usual = proposed(folder, &|name| judge(findings, found, &wanted(name)).is_ok());
    loop {
        let wanted = wanted(&console.ask("  The name of its collection", &usual)?);
        match judge(findings, found, &wanted) {
            Ok(()) => return Ok(wanted),
            Err(fault) => console.say(&format!("  {fault}"))?,
        }
    }
}

fn folders(console: &mut Console<'_>, findings: &Findings<'_>) -> Result<Vec<NamedFolder>, Fault> {
    console.say("Which folders should sift search?")?;
    for (name, origin) in &findings.config.collections {
        console.say(&format!("  {name}: {} (kept)", shown(origin)))?;
    }
    let mut found: Vec<NamedFolder> = Vec::new();
    loop {
        let written = console.ask("A folder, or Enter to go on", "")?;
        if written.is_empty() {
            return Ok(found);
        }
        let folder = match local(findings.packages.home, PathBuf::from(written)) {
            Ok(folder) => folder,
            Err(fault) => {
                console.say(&format!("  {fault}"))?;
                continue;
            }
        };
        let wanted = named(console, findings, &found, &folder)?;
        found.retain(|earlier| earlier.name != wanted.name);
        found.push(wanted);
    }
}

fn device(console: &mut Console<'_>, findings: &Findings<'_>) -> Result<WorkerDevice, Fault> {
    console.say(ROUTES)?;
    loop {
        match route(&console.ask("The route", findings.config.device.unwrap_or_default().written())?) {
            Ok(device) => return Ok(device),
            Err(fault) => console.say(&format!("  {fault}"))?,
        }
    }
}

fn package(console: &mut Console<'_>, findings: &Findings<'_>, kind: Purpose) -> Result<Pick, Fault> {
    let question = match kind {
        Purpose::Embedding => "\nThe model for search by meaning: a name, a folder, or none",
        Purpose::Ranking => "\nThe model that ranks what was found: a name, a folder, or none",
    };
    let first = findings.packages.entries.iter().find(|entry| findings.fresh && entry.kind == kind);
    let kept = held(&findings.config, kind).map(|folder| findings.shown(folder));
    let usual = kept.or_else(|| first.map(|entry| entry.name.to_owned())).unwrap_or_else(|| WITHOUT.to_owned());
    loop {
        let pick = Pick::of(Path::new(&console.ask(question, &usual)?));
        match findings.provision(Some(pick.clone()), kind) {
            Ok(_) => return Ok(pick),
            Err(fault) => console.say(&format!("  {fault}"))?,
        }
    }
}

pub(crate) fn ask_all(console: &mut Console<'_>, findings: &Findings<'_>, given: Answers) -> Result<Answers, Fault> {
    let Answers { collections, route, model, ranker } = given;
    Ok(Answers {
        collections: Some(collections.map_or_else(|| folders(console, findings), Ok)?),
        route: Some(route.map_or_else(|| device(console, findings), Ok)?),
        model: Some(model.map_or_else(|| package(console, findings, Purpose::Embedding), Ok)?),
        ranker: Some(ranker.map_or_else(|| package(console, findings, Purpose::Ranking), Ok)?),
    })
}

fn agreed(console: &mut Console<'_>, licence: &str) -> Result<bool, Fault> {
    loop {
        match console.ask(&format!("Accept the licence {licence}? yes or no"), "no")?.as_str() {
            "yes" | "y" => return Ok(true),
            "no" | "n" => return Ok(false),
            _ => console.say("  Write yes or no.")?,
        }
    }
}

pub(crate) fn ask_licences(
    console: &mut Console<'_>,
    downloads: &[&Provided],
    accepted: &mut BTreeSet<String>,
) -> Result<(), Fault> {
    if !downloads.is_empty() {
        console.say("\nTo be downloaded:")?;
    }
    for entry in downloads {
        let (size, publisher, page) = (gigabytes(entry.length()), entry.publisher(), entry.page());
        let Provided { name, licence, .. } = entry;
        console.say(&format!("  {name}: {size} from {publisher}, licence {licence}, {page}"))?;
    }
    let licences: BTreeSet<&str> = downloads.iter().map(|entry| entry.licence).collect();
    for licence in licences {
        if !accepted.contains(licence) && agreed(console, licence)? {
            accepted.insert(licence.to_owned());
        }
    }
    Ok(())
}

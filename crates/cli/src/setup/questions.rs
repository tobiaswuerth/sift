use std::iter::once;
use std::path::{Path, PathBuf};

use sift_engine::fault::Fault;
use sift_model::formula::Purpose;
use sift_model::gpu::gigabytes;
use sift_model::libraries::ModelRoute;
use sift_model::supplied::CPU_SPEED;
use sift_sync::folder::Folder;

use crate::models::held;
use crate::settle::{local, shown};
use crate::setup::answers::{Answers, NamedFolder, Pick, WITHOUT, route};
use crate::setup::console::Console;
use crate::setup::directions::{Routes, Supplies};
use crate::setup::plan::Findings;

const MEASURED: &str =
    "How fast is meant for the model for search by meaning, on the machine this project measures on.";
const WHOLE_TIMES: u64 = 100;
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

fn times(fastest: u64, speed: u64) -> String {
    let tenths = fastest.saturating_mul(10).checked_div(speed).unwrap_or_default();
    if tenths >= WHOLE_TIMES { format!("{}", tenths / 10) } else { format!("{}.{}", tenths / 10, tenths % 10) }
}

fn compared(fastest: &Supplies<'_>, route: ModelRoute, speed: u64) -> String {
    if fastest.route() == route {
        return "the fastest here".to_owned();
    }
    format!("about {} times slower than {}", times(fastest.libraries.speed, speed), fastest.route().word())
}

fn offers(routes: &Routes<'_>, fastest: &Supplies<'_>) -> Vec<String> {
    let machine = routes.gpu.as_ref().map_or_default(|gpu| {
        format!("This machine has the GPU {} with {}, driver {}.", gpu.name, gigabytes(gpu.memory), gpu.driver)
    });
    let mut lines = vec![format!("\nWhere should the models run? {machine}")];
    for supplies in &routes.offered {
        let (word, speed) = (supplies.route().word(), supplies.libraries.speed);
        let [size, disk, memory] = [supplies.bytes(), supplies.disk(), supplies.libraries.memory].map(gigabytes);
        let compared = compared(fastest, supplies.route(), speed);
        lines.push(format!(
            "  {word:<8}  {compared}: {size} to download, {disk} on the disk, {memory} of the GPU's memory"
        ));
    }
    lines.push(format!("  cpu       the processor alone, {}", compared(fastest, ModelRoute::Cpu, CPU_SPEED)));
    let unoffered = routes.unoffered.iter();
    lines.extend(unoffered.map(|barred| format!("  {:<8}  is not offered: {}", barred.route.word(), barred.why)));
    lines.push(MEASURED.to_owned());
    lines
}

fn course(console: &mut Console<'_>, findings: &Findings<'_>) -> Result<Option<ModelRoute>, Fault> {
    let directions = &findings.directions;
    let routes = directions.routes();
    let Some(fastest) = routes.offered.first() else {
        if directions.set.is_none() {
            console.say(&format!("\nThe models will run on the processor: {}", routes.hindrance()))?;
        }
        return Ok(None);
    };
    offers(routes, fastest).iter().try_for_each(|line| console.say(line))?;
    let usual = directions.set.unwrap_or_else(|| fastest.route()).word();
    loop {
        let chosen = route(&console.ask("The route", usual)?);
        match chosen.and_then(|route| directions.course(Some(route)).map(|_| route)) {
            Ok(route) => return Ok(Some(route)),
            Err(fault) => console.say(&format!("  {fault}"))?,
        }
    }
}

fn package(console: &mut Console<'_>, findings: &Findings<'_>, kind: Purpose) -> Result<Pick, Fault> {
    let question = match kind {
        Purpose::Embedding => "\nThe model for search by meaning: a name, a folder, or none",
        Purpose::Ranking => "\nThe model that ranks what was found: a name, a folder, or none",
    };
    let kept = held(&findings.config, kind).map(|folder| findings.shown(folder));
    let usual =
        kept.or_else(|| findings.owed(kind).map(|entry| entry.name.to_owned())).unwrap_or_else(|| WITHOUT.to_owned());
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
        route: route.map_or_else(|| course(console, findings), |route| Ok(Some(route)))?,
        model: Some(model.map_or_else(|| package(console, findings, Purpose::Embedding), Ok)?),
        ranker: Some(ranker.map_or_else(|| package(console, findings, Purpose::Ranking), Ok)?),
    })
}

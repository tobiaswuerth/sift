use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::approved::{APPROVED, idle};
use crate::audits::{self, Reviewed};
use crate::processes::told;
use crate::{census, exemptions, layers, origins, vetting};

const STORE_FOLDER: &str = "supply-chain";
const SECONDS_A_DAY: u64 = 86_400;

pub struct Chain<'a> {
    pub root: &'a Path,
    pub recorded: usize,
    pub trusted: usize,
    pub now: Duration,
}

fn trusted(chain: &Chain<'_>, store: &toml::Table) -> Vec<String> {
    let file = format!("{STORE_FOLDER}/audits.toml");
    let entries =
        |kind: &str| store.get(kind).and_then(toml::Value::as_table).into_iter().flat_map(toml::Table::values);
    let publishers: usize = entries("trusted").filter_map(toml::Value::as_array).map(Vec::len).sum();
    let mut found = Vec::new();
    if publishers != chain.trusted {
        let advice = if publishers > chain.trusted { exemptions::MORE } else { exemptions::FEWER_TRUSTED };
        found.push(format!("{publishers} publishers are trusted and {} is recorded: {advice}", chain.trusted));
    }
    found.extend(entries("wildcard-audits").next().map(|_| format!("{file} {}", exemptions::WILDCARD)));
    found
}

fn unread(file: &str, error: &dyn std::fmt::Display) -> io::Error {
    io::Error::other(format!("{STORE_FOLDER}/{file} cannot be read: {error}"))
}

fn text(root: &Path, file: &str) -> io::Result<String> {
    fs::read_to_string(root.join(STORE_FOLDER).join(file)).map_err(|error| unread(file, &error))
}

fn entries(file: &str, text: &str, kind: &str) -> io::Result<Vec<Reviewed>> {
    audits::read(text, kind).map_err(|error| unread(file, &error))
}

fn surveyed(chain: &Chain<'_>) -> io::Result<Vec<String>> {
    let settings = text(chain.root, "config.toml")?;
    let exempted = entries("config.toml", &settings, "exemptions")?;
    let lowered = settings.parse::<toml::Table>().is_ok_and(|held| held.contains_key("policy"));
    let policy = lowered.then(|| format!("{STORE_FOLDER}/config.toml {}", exemptions::LOWERED));
    let store = text(chain.root, "audits.toml")?;
    let audited = entries("audits.toml", &store, "audits")?;
    let trusted =
        trusted(chain, &store.parse::<toml::Table>().map_err(|error| unread("audits.toml", &error.message()))?);
    let graph = census::graph(chain.root)?;
    let dependencies = census::dependencies(&graph);
    let today = chain.now.as_secs().checked_div(SECONDS_A_DAY).unwrap_or_default();
    let found = [
        exemptions::judged(&exempted, &dependencies, chain.recorded),
        audits::dated(&audited, &dependencies, today),
        audits::departed(&audited, &dependencies),
        trusted,
        policy.into_iter().collect(),
        audits::sentences(&audited),
        audits::aged(&dependencies, today),
        origins::strangers(&dependencies),
        origins::fetching(&graph),
        idle(&layers::read(&graph), APPROVED),
    ];
    Ok(found.concat())
}

#[must_use]
pub fn faults(chain: &Chain<'_>) -> Vec<String> {
    surveyed(chain).unwrap_or_else(|error| vec![format!("the supply chain cannot be judged: {error}")])
}

pub fn vetted(vet: &mut Command, chain: &Chain<'_>, limit: Duration, say: &mut dyn FnMut(&str)) -> bool {
    let passed = vetting::vetted(vet, chain.root, limit, say);
    told(&faults(chain), say) && passed
}

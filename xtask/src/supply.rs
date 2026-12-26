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
    pub now: Duration,
}

fn entries(root: &Path, file: &str, kind: &str) -> io::Result<Vec<Reviewed>> {
    let named = |error: io::Error| io::Error::other(format!("{STORE_FOLDER}/{file} cannot be read: {error}"));
    let text = fs::read_to_string(root.join(STORE_FOLDER).join(file)).map_err(named)?;
    audits::read(&text, kind).map_err(named)
}

fn surveyed(chain: &Chain<'_>) -> io::Result<Vec<String>> {
    let exempted = entries(chain.root, "config.toml", "exemptions")?;
    let audited = entries(chain.root, "audits.toml", "audits")?;
    let graph = census::graph(chain.root)?;
    let dependencies = census::dependencies(&graph);
    let today = chain.now.as_secs().checked_div(SECONDS_A_DAY).unwrap_or_default();
    let found = [
        exemptions::judged(&exempted, &dependencies, chain.recorded),
        audits::dated(&audited, &dependencies, today),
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

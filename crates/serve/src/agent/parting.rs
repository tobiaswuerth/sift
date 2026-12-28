use std::collections::BTreeSet;

use sift_core::hash::ContentHash;
use sift_engine::reply::device_word;
use sift_engine::wording::first_few;
use sift_model::provided::PROVIDED;
use sift_proto::agent::{AgentHeld, HostingStands, HostingTold};

const NO_AGENT_RUNS: &str = "no agent runs for this folder";
const AGENT_ENDED: &str = "the agent ended";
const HELD_NOTHING: &str = "it held no model and no engine was joined";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Parting {
    Unneeded,
    Untold,
    Held(AgentHeld),
}

impl Parting {
    #[must_use]
    pub fn said(&self) -> String {
        match self {
            Self::Unneeded => NO_AGENT_RUNS.to_owned(),
            Self::Untold | Self::Held(_) => self.told_after(AGENT_ENDED),
        }
    }

    #[must_use]
    pub fn told_after(&self, ended: &str) -> String {
        match self {
            Self::Unneeded | Self::Untold => ended.to_owned(),
            Self::Held(held) => format!("{ended}: {}", holdings(held)),
        }
    }
}

fn named(package: ContentHash) -> String {
    let hash = package.to_string();
    PROVIDED.iter().find(|known| known.hash == hash).map_or(hash, |known| known.name.to_owned())
}

fn devices(hostings: &[HostingTold], package: ContentHash, stands: &[HostingStands]) -> Option<String> {
    let own = hostings.iter().filter(|hosting| hosting.package == package && stands.contains(&hosting.stands));
    let on: Vec<String> = own.map(|hosting| device_word(hosting.card)).collect();
    (!on.is_empty()).then(|| first_few(&on))
}

fn lain(hostings: &[HostingTold], package: ContentHash) -> Option<String> {
    let lying = devices(hostings, package, &[HostingStands::In, HostingStands::Leaving]);
    let loading = devices(hostings, package, &[HostingStands::Loading]);
    let places = [lying.map(|on| format!("on {on}")), loading.map(|on| format!("still loading on {on}"))];
    let places: Vec<String> = places.into_iter().flatten().collect();
    (!places.is_empty()).then(|| format!("{} {}", named(package), places.join(" and ")))
}

fn models(hostings: &[HostingTold]) -> Option<String> {
    let mut met = BTreeSet::new();
    let packages = hostings.iter().map(|hosting| hosting.package).filter(|package| met.insert(*package));
    let held: Vec<String> = packages.filter_map(|package| lain(hostings, package)).collect();
    match held.len() {
        0 => None,
        1 => Some(format!("it held the model {}", first_few(&held))),
        _ => Some(format!("it held the models {}", first_few(&held))),
    }
}

fn downloads(hostings: &[HostingTold]) -> Option<String> {
    let coming = hostings.iter().filter(|hosting| hosting.stands == HostingStands::Fetching);
    let coming: Vec<String> = coming.map(|hosting| named(hosting.package)).collect();
    match coming.len() {
        0 => None,
        1 => Some(format!("the download of {} was cut off", first_few(&coming))),
        _ => Some(format!("the downloads of {} were cut off", first_few(&coming))),
    }
}

fn holdings(held: &AgentHeld) -> String {
    let engines = match held.engines {
        0 => None,
        1 => Some("an engine was joined".to_owned()),
        several => Some(format!("{several} engines were joined")),
    };
    let calls = match held.calls {
        0 => None,
        1 => Some("a call was cut off".to_owned()),
        several => Some(format!("{several} calls were cut off")),
    };
    let users: Vec<String> = [engines, calls].into_iter().flatten().collect();
    let used = Some(users.join(" and ")).filter(|used| !used.is_empty());
    let hostings = &held.state.hostings;
    let clauses: Vec<String> = [models(hostings), downloads(hostings), used].into_iter().flatten().collect();
    if clauses.is_empty() { HELD_NOTHING.to_owned() } else { clauses.join("; ") }
}

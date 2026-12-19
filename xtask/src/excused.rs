use crate::ledger::Known;

pub struct Excused {
    pub package: &'static str,
    pub key: &'static str,
    pub hash: &'static str,
    pub mutant: &'static str,
    pub reason: &'static str,
}

pub const EXCUSED: &[Excused] = &[];

pub const TABLE: &str = "xtask/src/excused.rs";

fn names(entry: &Excused, one: &Known) -> bool {
    one.package == entry.package && one.key == entry.key
}

pub struct Expected<'a> {
    pub path: &'a str,
    pub mutant: &'a str,
}

#[must_use]
pub fn expected<'a>(chosen: &[&'a Known], excused: &'a [Excused]) -> Vec<Expected<'a>> {
    let mut found = Vec::new();
    for entry in excused {
        let current = |one: &&&Known| names(entry, one) && one.hash == entry.hash;
        found.extend(chosen.iter().find(current).map(|one| Expected { path: one.path.as_str(), mutant: entry.mutant }));
    }
    found
}

pub fn taken(expected: &mut Vec<Expected<'_>>, line: &str) -> bool {
    let Some((place, mutant)) = line.split_once(": ") else { return false };
    let Some(path) = place.rsplitn(3, ':').nth(2).map(|path| path.replace('\\', "/")) else { return false };
    let Some(at) = expected.iter().position(|one| one.path == path && one.mutant == mutant) else { return false };
    expected.swap_remove(at);
    true
}

fn fault(known: &[Known], entry: &Excused) -> Option<&'static str> {
    let Some(function) = known.iter().find(|one| names(entry, one)) else {
        return Some("names no function: remove the entry");
    };
    if function.hash != entry.hash {
        return Some("changed since its mutant was excused: mutate it again, then renew or remove the entry");
    }
    entry.reason.trim().is_empty().then_some("is excused without a reason: say why no test can tell the mutant")
}

#[must_use]
pub fn faults(known: &[Known], excused: &[Excused]) -> Vec<String> {
    let present = |entry: &&Excused| known.iter().any(|one| one.package == entry.package);
    let faulty = excused.iter().filter(present).filter_map(|entry| Some((entry, fault(known, entry)?)));
    faulty.map(|(entry, said)| format!("{TABLE}: {} {} {said}", entry.package, entry.key)).collect()
}

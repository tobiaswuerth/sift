use crate::ledger::Known;

pub struct Excused {
    pub package: &'static str,
    pub key: &'static str,
    pub hash: &'static str,
    pub mutant: &'static str,
    pub reason: &'static str,
}

pub const EXCUSED: &[Excused] = &[
    Excused {
        package: "crates/sched",
        key: "src/pool.rs work",
        hash: "45b3f3b8b89780c70972992926d87f67",
        mutant: "replace && with || in work",
        reason: "the guard keeps a thread from napping when work arrived between its last look and the lock it \
                 naps under; without it that work waits for the nap to end, which only a test that controls \
                 the moment between two statements could show, and no public interface offers one",
    },
    Excused {
        package: "crates/search",
        key: "src/expand.rs nearest",
        hash: "db190ce8e8d3ccf281cfccc2d9b753c9",
        mutant: "replace < with <= in nearest",
        reason: "a spelling that ties the best one in distance, documents held and text is the same spelling: \
                 taking it in its place returns the same text",
    },
    Excused {
        package: "crates/search",
        key: "src/rank.rs scale",
        hash: "aad56565b56c0b2ae1ede147ecd67bca",
        mutant: "replace / with * in scale",
        reason: "both lists a ranking blends are scaled over the same number of passages, so a spread taken times \
                 that number instead of divided by it shrinks both standard scores alike and keeps their order; \
                 a hit carries no score, so only the order shows",
    },
    Excused {
        package: "crates/search",
        key: "src/rank.rs scale",
        hash: "aad56565b56c0b2ae1ede147ecd67bca",
        mutant: "replace - with + in scale",
        reason: "adding the mean instead of subtracting it moves every score of a list by the same amount, which \
                 keeps their order; a hit carries no score, so only the order shows",
    },
];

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

fn fault(known: &[Known], entry: &Excused) -> Option<String> {
    let Some(function) = known.iter().find(|one| names(entry, one)) else {
        return Some("names no function: remove the entry".to_owned());
    };
    if function.hash != entry.hash {
        let now = &function.hash;
        return Some(format!(
            "changed since its mutant was excused (its hash is now {now}): mutate it again, then renew or remove the entry"
        ));
    }
    let unexplained = entry.reason.trim().is_empty();
    unexplained.then(|| "is excused without a reason: say why no test can tell the mutant".to_owned())
}

fn file(key: &str) -> &str {
    key.split_once(' ').map_or(key, |(file, _)| file)
}

#[must_use]
pub fn faults(known: &[Known], excused: &[Excused]) -> Vec<String> {
    let present =
        |entry: &&Excused| known.iter().any(|one| one.package == entry.package && file(&one.key) == file(entry.key));
    let faulty = excused.iter().filter(present).filter_map(|entry| Some((entry, fault(known, entry)?)));
    faulty.map(|(entry, said)| format!("{TABLE}: {} {} {said}", entry.package, entry.key)).collect()
}

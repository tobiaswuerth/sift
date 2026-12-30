use crate::ledger::Known;
use crate::mutations::Mutation;

pub struct Excused {
    pub package: &'static str,
    pub key: &'static str,
    pub hash: &'static str,
    pub mutant: &'static str,
    pub occurrence: usize,
    pub reason: &'static str,
}

pub const EXCUSED: &[Excused] = &[
    Excused {
        package: "crates/index",
        key: "src/vectors.rs bits",
        hash: "58fdc86da7cfd8ff6d11ca73f0074e3f",
        mutant: "replace | with ^ in bits",
        occurrence: 1,
        reason: "each bit of a byte is set at most once, so setting it with or and with exclusive or gives the same byte",
    },
    Excused {
        package: "crates/index",
        key: "src/collection.rs Filing::sweep",
        hash: "35acd9bd2e3aa4784a0ab8c48a401221",
        mutant: "replace > with >= in Filing<'a>::sweep",
        occurrence: 1,
        reason: "it decides only whether references to snapshots nobody holds are dropped from the list of issued ones; a sweep skips such references either way, and nothing outside reads the list",
    },
    Excused {
        package: "crates/index",
        key: "src/merge.rs Merge::least",
        hash: "9e17c461cb7f949c9b43aa4047099692",
        mutant: "replace < with <= in Merge<'_>::least",
        occurrence: 1,
        reason: "the two differ only when both terms are equal, and then either assigns the same text",
    },
    Excused {
        package: "crates/store",
        key: "src/publish.rs newer",
        hash: "48d9ba2b531c406695671fe004d013c0",
        mutant: "replace > with >= in newer",
        occurrence: 1,
        reason: "the manifest whose number equals the newest named one is itself named, and the sweep keeps a named file before it asks whether one is newer",
    },
    Excused {
        package: "crates/store",
        key: "src/disk.rs Written::seal",
        hash: "886e7a405f822539359a86974facfaf5",
        mutant: "replace <impl Draft for Written>::seal -> Result<(), Failure> with Ok(())",
        occurrence: 1,
        reason: "making the written file durable is invisible on a healthy file system; no test can fail when \
                 the flush is omitted without cutting power to the machine",
    },
    Excused {
        package: "crates/serve",
        key: "src/wire/texts.rs TextList::visit_unit",
        hash: "16babc3651da8f35f147af9102411c95",
        mutant: "replace <impl Visitor<'de> for TextList>::visit_unit -> Result<Self::Value, E> with Ok(Default::default())",
        occurrence: 1,
        reason: "the value type is Vec<String> whose Default::default() is Vec::new(), so the mutant \
                 returns the same empty list when a null is read as a text list",
    },
    Excused {
        package: "xtask",
        key: "src/comments.rs Scanner::holds_comment",
        hash: "f1e0b4b65f0e5bf97412258f9b2bbc55",
        mutant: "replace < with <= in Scanner::holds_comment",
        occurrence: 1,
        reason: "at the end of a line the extra pass reads beyond the line and every state advances past \
                 the end, returning the same commented flag, so no source changes its verdict",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs Gatherer::visit_path",
        hash: "369c0494b31a54a00fa6961b3de552a0",
        mutant: "replace > with >= in <impl Visit<'a> for Gatherer<'_>>::visit_path",
        occurrence: 1,
        reason: "a single-segment path is crate, self, super or a local name; under its own module it \
                 never resolves to a sibling declared later, so no order fault changes",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs absolute",
        hash: "53d22c03696b17529a553aab6818e433",
        mutant: "replace match guard children.iter().any(|child| child == named) with true in absolute",
        occurrence: 1,
        reason: "a first segment that is not a child resolves to a path inside the same module; every \
                 caller then requires a child there or a divergence between two different modules, \
                 which that path cannot produce",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs absolute",
        hash: "53d22c03696b17529a553aab6818e433",
        mutant: "replace == with != in absolute",
        occurrence: 2,
        reason: "only a module holding exactly one child differs, and there a relative or aliased name \
                 changes no module order or undeclared fault: the divergence or declaration place it \
                 would change does not exist in that module",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs ordered",
        hash: "07124ed3b1a59ea89be18faf2c902cc6",
        mutant: "replace > with >= in ordered",
        occurrence: 1,
        reason: "the two segments at the shared prefix differ by construction, so their declaration \
                 places can never be equal and the comparison is the same",
    },
    Excused {
        package: "xtask",
        key: "src/lapses.rs last",
        hash: "f7d2bf1d1151de5789d9ab05de13a67a",
        mutant: "replace last -> &str with \"\"",
        occurrence: 1,
        reason: "the last name only picks the list of an index in which a piece is then looked for by its \
                 whole name, so one list for all finds the same pieces and is only slower",
    },
    Excused {
        package: "xtask",
        key: "src/lapses.rs last",
        hash: "f7d2bf1d1151de5789d9ab05de13a67a",
        mutant: "replace last -> &str with \"xyzzy\"",
        occurrence: 1,
        reason: "the last name only picks the list of an index in which a piece is then looked for by its \
                 whole name, so one list for all finds the same pieces and is only slower",
    },
    Excused {
        package: "xtask",
        key: "src/shapes.rs Aliased::visit_item_use",
        hash: "58d35ef8d1f344a435af1b8cd6c3d8f6",
        mutant: "replace && with || in <impl Visit<'a> for Aliased>::visit_item_use",
        occurrence: 1,
        reason: "it lets in only an import of everything, whose alias is empty, and an alias `_`; a type \
                 is written under neither name, and every reader of the three sets asks for the name of \
                 a type",
    },
    Excused {
        package: "xtask",
        key: "src/queue.rs Position::leave",
        hash: "e2e70f18296e5874e990bc609135d3df",
        mutant: "replace Position::leave with ()",
        occurrence: 1,
        reason: "the position is taken by value, so its file is closed when the call returns whether \
                 or not the body drops it",
    },
    Excused {
        package: "xtask",
        key: "src/imports.rs Resolver::plain",
        hash: "932f6d4886d11d486afcc5486b90f43a",
        mutant: "replace Resolver<'r>::plain -> bool with false",
        occurrence: 1,
        reason: "a shortcut: the long way spells a path whose first name nothing renames as itself and \
                 follows it to itself; the two differ only for a path without a name, and a path that \
                 was parsed has one",
    },
];

pub const TABLE: &str = "xtask/src/excused.rs";

fn names(entry: &Excused, one: &Known) -> bool {
    one.package == entry.package && one.key == entry.key
}

pub struct Expected<'a> {
    pub one: &'a Known,
    pub mutant: &'a str,
    pub line: Option<&'a str>,
}

#[must_use]
pub fn expected<'a>(chosen: &[&'a Known], found: &[Mutation<'a>], excused: &'a [Excused]) -> Vec<Expected<'a>> {
    let mut expected = Vec::new();
    for entry in excused {
        let current = |one: &&Known| names(entry, one) && one.hash == entry.hash;
        let Some(one) = chosen.iter().copied().find(current) else { continue };
        let equal = found.iter().filter(|mutation| mutation.change() == entry.mutant && mutation.within(one));
        let line =
            equal.zip(1_usize..).find(|(_, place)| *place == entry.occurrence).map(|(mutation, _)| mutation.line());
        expected.push(Expected { one, mutant: entry.mutant, line });
    }
    expected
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

#[must_use]
pub fn faults(known: &[Known], excused: &[Excused]) -> Vec<String> {
    let held = |entry: &&Excused| known.iter().any(|one| one.package == entry.package || one.path == TABLE);
    let faulty = excused.iter().filter(held).filter_map(|entry| Some((entry, fault(known, entry)?)));
    faulty.map(|(entry, said)| format!("{TABLE}: {} {} {said}", entry.package, entry.key)).collect()
}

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
        package: "crates/index",
        key: "src/words.rs Terms::peek",
        hash: "f311eb60ce21670e1582c30989f4ed4f",
        mutant: "replace < with <= in Terms<'_>::peek",
        reason: "at the last block the mutant asks for one block more, which holds no term, and the walk ends at the same place",
    },
    Excused {
        package: "crates/index",
        key: "src/vectors.rs bits",
        hash: "58fdc86da7cfd8ff6d11ca73f0074e3f",
        mutant: "replace | with ^ in bits",
        reason: "each bit of a byte is set at most once, so setting it with or and with exclusive or gives the same byte",
    },
    Excused {
        package: "crates/index",
        key: "src/texts.rs quad",
        hash: "513c0353a0f321abb48c82b8110ea0fe",
        mutant: "replace | with ^ in quad",
        reason: "the low half fills bits 0 to 31 and the high half bits 32 to 63, so the two never overlap and or equals exclusive or",
    },
    Excused {
        package: "crates/index",
        key: "src/collection.rs Filing::sweep",
        hash: "5cb58a3687eaac7d51f96d629a9a3495",
        mutant: "replace > with >= in Filing<'a>::sweep",
        reason: "it decides only whether references to snapshots nobody holds are dropped from the list of issued ones; a sweep skips such references either way, and nothing outside reads the list",
    },
    Excused {
        package: "crates/index",
        key: "src/merge.rs Merge::least",
        hash: "2bad9754089dba9a575a3e2ca179ec11",
        mutant: "replace < with <= in Merge<'_>::least",
        reason: "the two differ only when both terms are equal, and then either assigns the same text",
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
    Excused {
        package: "crates/sync",
        key: "src/merge.rs due",
        hash: "6fe48fe7786d1edcca3a4ab38baf7fc4",
        mutant: "replace < with <= in due",
        reason: "the cap admits a part of exactly 16777216 live rows; a test would have to build a segment of that \
                 many rows with its text and coded files written, which no test can afford, and every part below \
                 the cap takes the same path in both readings",
    },
    Excused {
        package: "crates/sync",
        key: "src/merge.rs Replacing::published",
        hash: "31236696fe3b99497cbcb026b0092c32",
        mutant: "replace > with < in Replacing<'_>::published",
        reason: "a merged segment writes only the rows whose text was kept, so its row count is positive only when \
                 its kept text count is positive; the mutant decides from the kept text count alone and keeps or \
                 drops the same segment",
    },
    Excused {
        package: "crates/sync",
        key: "src/meaning.rs encode",
        hash: "f2018ecb58f464587a6c7d9ad1dcd322",
        mutant: "replace <= with > in encode",
        reason: "the predicate only decides how many ready units join one encoding lease and a lease always takes \
                 at least one; every row is encoded once whatever the batch size, and which units are ready at \
                 the moment of the lease follows the pool's schedule, so no deterministic test can pin it",
    },
    Excused {
        package: "crates/sync",
        key: "src/meaning.rs tuned",
        hash: "54a535cdcee38850b69e1180c54e85c4",
        mutant: "replace tuned -> u64 with 0",
        reason: "the tuned budget only bounds how many ready units join a later encoding lease and the clamp \
                 turns a constant into the least budget; the same rows are encoded and stored, and the batch \
                 boundary follows the pool's schedule so no deterministic test can pin it",
    },
    Excused {
        package: "crates/sync",
        key: "src/meaning.rs tuned",
        hash: "54a535cdcee38850b69e1180c54e85c4",
        mutant: "replace tuned -> u64 with 1",
        reason: "the tuned budget only bounds how many ready units join a later encoding lease and the clamp \
                 turns a constant into the least budget; the same rows are encoded and stored, and the batch \
                 boundary follows the pool's schedule so no deterministic test can pin it",
    },
    Excused {
        package: "crates/sync",
        key: "src/sync.rs folds",
        hash: "9454cf5f31c85fa33484d8d24ccd162c",
        mutant: "replace < with <= in folds",
        reason: "the cap only limits how many folds one look starts before the run publishes and looks again; \
                 the loop repeats until no fold is due, so at most one more fold starts in the first look and \
                 the same folds with the same targets run",
    },
    Excused {
        package: "crates/sync",
        key: "src/run.rs Claims::settle",
        hash: "787124869c25f41816c4534f9e95029b",
        mutant: "replace Claims::settle with ()",
        reason: "a claim kept after its content was published only lets a later duplicate take the held path \
                 instead of the stored lookup, which answers the same (the content is already stored) inside \
                 the same run, and the claim dies with the run",
    },
    Excused {
        package: "crates/search",
        key: "src/rank.rs unscored",
        hash: "86253eb972d53fb22200680ff44a9e4a",
        mutant: "replace unscored -> Vec<Vec<f32>> with vec![]",
        reason: "the fallback runs only when no candidate pair could be read, which cannot happen inside \
                 one immutable snapshot, and with no pair every list is empty so the answer has no hits \
                 whatever placeholder list is returned",
    },
    Excused {
        package: "crates/search",
        key: "src/rank.rs unscored",
        hash: "86253eb972d53fb22200680ff44a9e4a",
        mutant: "replace unscored -> Vec<Vec<f32>> with vec![vec![]]",
        reason: "the fallback runs only when no candidate pair could be read, which cannot happen inside \
                 one immutable snapshot, and with no pair every list is empty so the answer has no hits \
                 whatever placeholder list is returned",
    },
    Excused {
        package: "crates/search",
        key: "src/rank.rs unscored",
        hash: "86253eb972d53fb22200680ff44a9e4a",
        mutant: "replace unscored -> Vec<Vec<f32>> with vec![vec![0.0]]",
        reason: "the fallback runs only when no candidate pair could be read, which cannot happen inside \
                 one immutable snapshot, and a placeholder score of zero is never read: blending leaves a \
                 list with fewer than two scores in its order",
    },
    Excused {
        package: "crates/search",
        key: "src/rank.rs unscored",
        hash: "86253eb972d53fb22200680ff44a9e4a",
        mutant: "replace unscored -> Vec<Vec<f32>> with vec![vec![1.0]]",
        reason: "the fallback runs only when no candidate pair could be read, which cannot happen inside \
                 one immutable snapshot, and a placeholder score of one is never read: blending leaves a \
                 list with fewer than two scores in its order",
    },
    Excused {
        package: "crates/search",
        key: "src/rank.rs unscored",
        hash: "86253eb972d53fb22200680ff44a9e4a",
        mutant: "replace unscored -> Vec<Vec<f32>> with vec![vec![-1.0]]",
        reason: "the fallback runs only when no candidate pair could be read, which cannot happen inside \
                 one immutable snapshot, and a placeholder score of minus one is never read: blending \
                 leaves a list with fewer than two scores in its order",
    },
    Excused {
        package: "crates/store",
        key: "src/catalog.rs Cursor::front",
        hash: "19ce3a3f2209461d32cb9befa087e055",
        mutant: "replace < with <= in Cursor<'_>::front",
        reason: "the mutant takes one more empty step before stopping; no entry lies past the cursor, so the \
                 returned entry is the same",
    },
    Excused {
        package: "crates/store",
        key: "src/catalog.rs merge",
        hash: "ccaf56a8a8e33963d1033d35baf4276e",
        mutant: "replace < with <= in merge",
        reason: "when the two names are equal the mutant copies the second where the first stands; both hold the \
                 same name and the order of equal entries is not read",
    },
    Excused {
        package: "crates/store",
        key: "src/disk.rs Written::seal",
        hash: "886e7a405f822539359a86974facfaf5",
        mutant: "replace <impl Draft for Written>::seal -> Result<(), Failure> with Ok(())",
        reason: "making the written file durable is invisible on a healthy file system; no test can fail when \
                 the flush is omitted without cutting power to the machine",
    },
    Excused {
        package: "crates/cli",
        key: "src/start.rs Launch::create",
        hash: "b44da525096feaa83593005318fe7d70",
        mutant: "delete field cb from struct STARTUPINFOW expression in Launch::create",
        reason: "the Windows call created the process with the startup structure's size field left zero \
                 exactly as before, so nothing a test can start or refuse through the command line tells \
                 the omission",
    },
    Excused {
        package: "crates/cli",
        key: "src/start.rs Launch::create",
        hash: "b44da525096feaa83593005318fe7d70",
        mutant: "replace != with == in Launch::create",
        reason: "the handles of a created process are closed only when the call succeeded; the mutant \
                 leaves them open until the short-lived command exits, and no test through the public \
                 interface reads the process's handle table",
    },
    Excused {
        package: "crates/serve",
        key: "src/http/door.rs Listening::close",
        hash: "9668e0040323175c97c4ed4633a76fc8",
        mutant: "replace Listening::close with ()",
        reason: "Host is the only owner of Listening; with close emptied both Host::drop and the field's \
                 Drop call the emptied close and then the runtime field drops, aborting its tasks and \
                 closing the listener, which is all a test can observe; only draining in-flight requests \
                 before shutdown differs, which no deterministic test through the public interface reads",
    },
    Excused {
        package: "crates/serve",
        key: "src/wire/texts.rs TextList::visit_unit",
        hash: "16babc3651da8f35f147af9102411c95",
        mutant: "replace <impl Visitor<'de> for TextList>::visit_unit -> Result<Self::Value, E> with Ok(Default::default())",
        reason: "the value type is Vec<String> whose Default::default() is Vec::new(), so the mutant \
                 returns the same empty list when a null is read as a text list",
    },
    Excused {
        package: "crates/serve",
        key: "src/http/door.rs Listening::drop",
        hash: "69742cb6eaf9dfb81eb23e1b1b7d43bd",
        mutant: "replace <impl Drop for Listening>::drop with ()",
        reason: "Host is the only owner of Listening and Host::drop calls self.listening.close() before \
                 the field is dropped, so emptying the field's Drop leaves the one real close in place",
    },
    Excused {
        package: "xtask",
        key: "src/comments.rs Scanner::holds_comment",
        hash: "f1e0b4b65f0e5bf97412258f9b2bbc55",
        mutant: "replace < with <= in Scanner::holds_comment",
        reason: "at the end of a line the extra pass reads beyond the line and every state advances past \
                 the end, returning the same commented flag, so no source changes its verdict",
    },
    Excused {
        package: "xtask",
        key: "src/guard.rs written",
        hash: "925dfba71e2cf73bc15a14d73870c7d1",
        mutant: "replace > with >= in written",
        reason: "the case added at index zero only skips the command word cargo itself, which never \
                 names a path of the gate",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs Gatherer::visit_path",
        hash: "369c0494b31a54a00fa6961b3de552a0",
        mutant: "replace > with >= in <impl Visit<'a> for Gatherer<'_>>::visit_path",
        reason: "a single-segment path is crate, self, super or a local name; under its own module it \
                 never resolves to a sibling declared later, so no order fault changes",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs absolute",
        hash: "53d22c03696b17529a553aab6818e433",
        mutant: "replace match guard children.iter().any(|child| child == named) with true in absolute",
        reason: "a first segment that is not a child resolves to a path inside the same module; every \
                 caller then requires a child there or a divergence between two different modules, \
                 which that path cannot produce",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs absolute",
        hash: "53d22c03696b17529a553aab6818e433",
        mutant: "replace == with != in absolute",
        reason: "only a module holding exactly one child differs, and there a relative or aliased name \
                 changes no module order or undeclared fault: the divergence or declaration place it \
                 would change does not exist in that module",
    },
    Excused {
        package: "xtask",
        key: "src/levels.rs ordered",
        hash: "b7db206b36531342e108f872608268d1",
        mutant: "replace > with >= in ordered",
        reason: "the two segments at the shared prefix differ by construction, so their declaration \
                 places can never be equal and the comparison is the same",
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

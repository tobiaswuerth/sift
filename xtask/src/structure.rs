use std::path::Path;

use crate::bans::{self, Scope};
use crate::syntax::Parsed;
use crate::{
    allowed, api, approved, audits, bounds, comments, complexity, configs, docnames, duplicates, encoding, excused,
    expectations, folders, globals, hatches, hazards, lapses, layers, ledger, levels, lookups, manifests, methods,
    names, paths, shapes, sized, sizes, sources, surfaces, syntax, trials, unbounded,
};

fn excepted(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut faults = hazards::faults(parsed, allowed::ALLOWED);
    faults.extend(globals::faults(parsed, allowed::GLOBALS));
    faults.extend(bounds::faults(parsed, &[unbounded::BOUNDS, sized::SIZED].concat()));
    faults.extend(lapses::faults(parsed, &[allowed::ALLOWED, allowed::GLOBALS, unbounded::BOUNDS, sized::SIZED]));
    faults
}

#[must_use]
pub fn faults(root: &Path) -> Vec<String> {
    let sources = match sources::read(root) {
        Ok(sources) => sources,
        Err(error) => {
            return vec![format!("the sources under {} cannot be read: {error}", root.display())];
        }
    };
    let mut faults = match layers::packages("cargo", root) {
        Ok(packages) => [layers::faults(&packages), approved::faults(&packages, approved::APPROVED)].concat(),
        Err(error) => vec![format!("cargo metadata could not be read: {error}")],
    };
    match manifests::faults(root) {
        Ok(found) => faults.extend(found),
        Err(error) => faults.push(format!("the crates' manifests cannot be read: {error}")),
    }
    faults.extend(configs::faults(root));
    faults.extend(audits::faults(root));
    let trees = syntax::parse(&sources);
    faults.extend(trees.faults);
    faults.extend(sizes::faults(&sources));
    faults.extend(encoding::faults(&sources));
    faults.extend(methods::faults(&trees.parsed));
    faults.extend(paths::faults(&trees.parsed, bans::BANS, Scope::Product));
    faults.extend(paths::faults(&trees.parsed, bans::TEST_BANS, Scope::Tests));
    faults.extend(paths::faults(&trees.parsed, bans::EVERYWHERE, Scope::All));
    faults.extend(paths::globs(&trees.parsed));
    faults.extend(bans::faults(&sources, bans::TRIAL_BANS, Scope::Trials));
    faults.extend(bans::drives(&sources));
    faults.extend(hatches::faults(&trees.parsed));
    faults.extend(names::faults(&trees.parsed));
    faults.extend(duplicates::faults(&sources));
    faults.extend(duplicates::twins(&trees.parsed));
    faults.extend(comments::faults(&sources));
    faults.extend(shapes::faults(&trees.parsed));
    faults.extend(complexity::faults(&trees.parsed));
    faults.extend(levels::faults(&trees.parsed));
    faults.extend(folders::faults(&sources));
    faults.extend(excepted(&trees.parsed));
    faults.extend(lookups::faults(&trees.parsed));
    faults.extend(surfaces::faults(&trees.parsed, surfaces::SURFACES));
    faults.extend(api::faults(root, &trees.parsed));
    faults.extend(docnames::faults(root, &trees.parsed));
    match expectations::faults(root, &trees.parsed) {
        Ok(found) => faults.extend(found),
        Err(error) => faults.push(format!("the golden files cannot be read: {error}")),
    }
    faults.extend(trials::faults(&sources, &trees.parsed));
    faults.extend(excused::faults(&ledger::known(&trees.parsed), excused::EXCUSED));
    faults
}

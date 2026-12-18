use std::path::Path;

use crate::bans::{self, Scope};
use crate::{
    approved, comments, complexity, duplicates, layers, levels, manifests, methods, names, shapes, sizes, sources,
    syntax, trials,
};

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
    let trees = syntax::parse(&sources);
    faults.extend(trees.faults);
    faults.extend(sizes::faults(&sources));
    faults.extend(methods::faults(&trees.parsed));
    faults.extend(bans::faults(&sources, bans::BANS, Scope::Product));
    faults.extend(bans::faults(&sources, bans::CODE_BANS, Scope::Code));
    faults.extend(bans::faults(&sources, bans::TEST_BANS, Scope::Tests));
    faults.extend(bans::faults(&sources, bans::TRIAL_BANS, Scope::Trials));
    faults.extend(bans::faults(&sources, bans::HATCHES, Scope::All));
    faults.extend(bans::conditions(&sources));
    faults.extend(names::faults(&sources));
    faults.extend(duplicates::faults(&sources));
    faults.extend(comments::faults(&sources));
    faults.extend(shapes::faults(&trees.parsed));
    faults.extend(complexity::faults(&trees.parsed));
    faults.extend(levels::faults(&trees.parsed));
    faults.extend(trials::faults(&sources, &trees.parsed));
    faults
}

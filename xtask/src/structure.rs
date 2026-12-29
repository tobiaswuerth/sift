use std::path::Path;

use crate::allowed::Allowed;
use crate::bans::{self, Scope};
use crate::excused::Excused;
use crate::lapses::List;
use crate::syntax::Parsed;
use crate::{
    allowed, allowed_models, api, approved, bounds, comments, complexity, configs, docnames, duplicates, encoding,
    excused, expectations, folders, globals, hatches, hazards, lapses, layers, ledger, levels, lookups, manifests,
    methods, names, outside, paths, reaches, shapes, sized, sizes, sources, surfaces, syntax, trials, unbounded,
    unbounded_above, unbounded_models, unbounded_sync, unbounded_talks,
};

pub struct Lists<'a> {
    pub hazards: &'a [Allowed],
    pub model_hazards: &'a [Allowed],
    pub globals: &'a [Allowed],
    pub unbounded: &'a [Allowed],
    pub talk_bounds: &'a [Allowed],
    pub model_bounds: &'a [Allowed],
    pub sync_bounds: &'a [Allowed],
    pub unbounded_above: &'a [Allowed],
    pub sized: &'a [Allowed],
    pub excused: &'a [Excused],
}

pub const ALLOWLISTS: Lists<'static> = Lists {
    hazards: allowed::ALLOWED,
    model_hazards: allowed_models::ALLOWED_OF_MODELS,
    globals: allowed::GLOBALS,
    unbounded: unbounded::BOUNDS,
    talk_bounds: unbounded_talks::BOUNDS_OF_TALKS,
    model_bounds: unbounded_models::BOUNDS_OF_MODELS,
    sync_bounds: unbounded_sync::BOUNDS_OF_SYNC,
    unbounded_above: unbounded_above::BOUNDS_ABOVE,
    sized: sized::SIZED,
    excused: excused::EXCUSED,
};

fn excepted(parsed: &[Parsed<'_>], lists: &Lists<'_>) -> Vec<String> {
    let mut faults = hazards::faults(parsed, &[lists.hazards, lists.model_hazards].concat());
    faults.extend(globals::faults(parsed, lists.globals));
    let low = [lists.unbounded, lists.talk_bounds, lists.model_bounds];
    let high = [lists.sync_bounds, lists.unbounded_above, lists.sized];
    faults.extend(bounds::faults(parsed, &[low.concat(), high.concat()].concat()));
    let listed = [
        List { file: "xtask/src/allowed.rs", entries: lists.hazards },
        List { file: "xtask/src/allowed_models.rs", entries: lists.model_hazards },
        List { file: "xtask/src/allowed.rs", entries: lists.globals },
        List { file: "xtask/src/unbounded.rs", entries: lists.unbounded },
        List { file: "xtask/src/unbounded_talks.rs", entries: lists.talk_bounds },
        List { file: "xtask/src/unbounded_models.rs", entries: lists.model_bounds },
        List { file: "xtask/src/unbounded_sync.rs", entries: lists.sync_bounds },
        List { file: "xtask/src/unbounded_above.rs", entries: lists.unbounded_above },
        List { file: "xtask/src/sized.rs", entries: lists.sized },
    ];
    faults.extend(lapses::faults(parsed, &listed));
    faults
}

#[must_use]
pub fn unsigned(root: &Path) -> Vec<String> {
    let Ok(sources) = sources::read(root) else { return Vec::new() };
    let judged = expectations::unsigned(root, &syntax::parse(&sources).parsed);
    judged.unwrap_or_else(|error| vec![format!("which tests were never signed cannot be judged: {error}")])
}

#[must_use]
pub fn faults(root: &Path, lists: &Lists<'_>) -> Vec<String> {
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
    let trees = syntax::parse(&sources);
    faults.extend(trees.faults);
    faults.extend(sizes::faults(&sources));
    faults.extend(encoding::faults(&sources));
    faults.extend(methods::faults(&trees.parsed));
    faults.extend(paths::faults(&trees.parsed, bans::BANS, Scope::Product));
    faults.extend(paths::faults(&trees.parsed, bans::TEST_BANS, Scope::Tests));
    faults.extend(paths::faults(&trees.parsed, bans::EVERYWHERE, Scope::All));
    faults.extend(paths::globs(&trees.parsed));
    faults.extend(reaches::faults(&trees.parsed));
    faults.extend(hatches::faults(&trees.parsed));
    faults.extend(names::faults(&trees.parsed));
    faults.extend(duplicates::faults(&sources));
    faults.extend(duplicates::twins(&trees.parsed));
    faults.extend(comments::faults(&sources));
    faults.extend(shapes::faults(&trees.parsed));
    faults.extend(complexity::faults(&trees.parsed));
    faults.extend(outside::faults(&trees.parsed));
    faults.extend(levels::faults(&trees.parsed));
    faults.extend(folders::faults(&sources));
    faults.extend(excepted(&trees.parsed, lists));
    faults.extend(lookups::faults(&trees.parsed));
    faults.extend(surfaces::faults(&trees.parsed, surfaces::SURFACES));
    faults.extend(api::faults(root, &trees.parsed));
    faults.extend(docnames::faults(root, &trees.parsed));
    match expectations::faults(root, &trees.parsed) {
        Ok(found) => faults.extend(found),
        Err(error) => faults.push(format!("the records of the tests cannot be judged: {error}")),
    }
    faults.extend(trials::faults(&sources, &trees.parsed));
    faults.extend(excused::faults(&ledger::known(&trees.parsed), lists.excused));
    faults
}

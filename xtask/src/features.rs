use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::Path;

use crate::children::program;
use crate::waits::{ANSWER, answered};

pub const LACKED: &str = "that the tests have: name the feature on the workspace's dependency so that every build has it, or list it in xtask/src/features.rs with the reason why it changes nothing the program runs";
pub const IN_VAIN: &str =
    "is listed in xtask/src/features.rs, but no shipped program lacks it any more: remove the entry";
pub const EVERY_FEATURE: &str = "*";
pub const BUILT_FOR: &[&str] = &["x86_64-pc-windows-msvc", "x86_64-unknown-linux-gnu"];
const SHAPE: &str = "{p}|{f}";
const WHOLE_EDGES: &str = "normal,dev,no-proc-macro";
const ALONE_EDGES: &str = "normal,no-proc-macro";
const REPEATED: &str = "(*)";

pub struct Accepted {
    pub package: &'static str,
    pub feature: &'static str,
    pub reason: &'static str,
}

pub const ACCEPTED: &[Accepted] = &[
    Accepted {
        package: "bitflags",
        feature: "std",
        reason: "changes only the error of parsing flags from text, which neither pdfium-render nor png, its users in the convert worker, does",
    },
    Accepted {
        package: "constant_time_eq",
        feature: "default",
        reason: "a name for `std` alone, which the program has; no line of the crate asks for `default`",
    },
    Accepted {
        package: "either",
        feature: "default",
        reason: "a name for `std` alone, which the program has; no line of the crate asks for `default`",
    },
    Accepted {
        package: "indexmap",
        feature: "default",
        reason: "a name for `std`, which is listed here with the reason why it changes nothing",
    },
    Accepted {
        package: "indexmap",
        feature: "std",
        reason: "adds a default hasher and the constructors that use it; serde_json, its one user, names its own hasher, and code that compiles without them cannot call them",
    },
    Accepted {
        package: "libc",
        feature: "default",
        reason: "a name for `std`, which is listed here with the reason why it changes nothing",
    },
    Accepted {
        package: "libc",
        feature: "std",
        reason: "makes the crate link the standard library, which the program links anyway; no declaration is there or differs because of it",
    },
    Accepted {
        package: "memchr",
        feature: "default",
        reason: "a name for `std` alone, which the program has; no line of the crate asks for `default`",
    },
    Accepted {
        package: "once_cell",
        feature: "default",
        reason: "a name for `std`, which is listed here with the reason why it changes nothing",
    },
    Accepted {
        package: "once_cell",
        feature: "std",
        reason: "adds the cells of `sync` and `unsync`; ahash, its one user in the model worker, takes the box of `race`, whose code is the same with and without it",
    },
    Accepted {
        package: "serde",
        feature: "alloc",
        reason: "with `std`, which the program has, every item that `alloc` could choose is chosen already",
    },
    Accepted {
        package: "smallvec",
        feature: "const_new",
        reason: "adds constructors that may be called where a constant is built; code that compiles without them calls none of them",
    },
    Accepted {
        package: "thiserror",
        feature: "default",
        reason: "a name for `std`, which is listed here with the reason why it changes nothing",
    },
    Accepted {
        package: "thiserror",
        feature: "std",
        reason: "adds what a derived error needs for a path or a backtrace among its fields; a derive that needed it would not compile without, so the code made is the same",
    },
    Accepted {
        package: "windows-sys",
        feature: EVERY_FEATURE,
        reason: "each feature adds one module of declarations; nothing that is there without a feature is defined otherwise with it",
    },
    Accepted {
        package: "zerocopy",
        feature: "derive",
        reason: "adds the derive macros that half asks for, below tiff in the convert worker: ppv-lite86, through which alone the model worker comes to zerocopy, derives nothing with them, so its code is the same with and without",
    },
    Accepted {
        package: "zerocopy",
        feature: "zerocopy-derive",
        reason: "adds the derive macros that half asks for, below tiff in the convert worker: ppv-lite86, through which alone the model worker comes to zerocopy, derives nothing with them, so its code is the same with and without",
    },
];

pub type FeatureSets = BTreeMap<String, BTreeSet<String>>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Lack {
    pub program: String,
    pub target: String,
    pub package: String,
    pub feature: String,
}

pub struct Built<'a> {
    pub program: &'a str,
    pub target: &'a str,
    pub whole: &'a FeatureSets,
    pub alone: &'a FeatureSets,
}

#[must_use]
pub fn held(tree: &str) -> FeatureSets {
    let mut held = FeatureSets::new();
    for line in tree.lines() {
        let Some((package, listed)) = line.split_once('|') else { continue };
        let mut words = package.split_whitespace();
        let (Some(name), Some(version)) = (words.next(), words.next()) else { continue };
        let named = listed.trim().trim_end_matches(REPEATED).split(',').map(str::trim);
        let features = named.filter(|feature| !feature.is_empty()).map(str::to_owned);
        held.entry(format!("{name} {version}")).or_default().extend(features);
    }
    held
}

#[must_use]
pub fn lacks(built: &Built<'_>) -> Vec<Lack> {
    let mut found = Vec::new();
    for (package, alone) in built.alone {
        let Some(whole) = built.whole.get(package) else { continue };
        let name = package.split_whitespace().next().unwrap_or(package);
        found.extend(whole.difference(alone).map(|feature| Lack {
            program: built.program.to_owned(),
            target: built.target.to_owned(),
            package: name.to_owned(),
            feature: feature.clone(),
        }));
    }
    found
}

fn covers(entry: &Accepted, lack: &Lack) -> bool {
    entry.package == lack.package && (entry.feature == EVERY_FEATURE || entry.feature == lack.feature)
}

fn told(lack: &Lack) -> String {
    let Lack { program, target, package, feature } = lack;
    format!("{program} built alone for {target} lacks the feature `{feature}` of {package} {LACKED}")
}

#[must_use]
pub fn judged(lacks: &[Lack], accepted: &[Accepted]) -> Vec<String> {
    let unlisted = lacks.iter().filter(|lack| !accepted.iter().any(|entry| covers(entry, lack)));
    let mut found: BTreeSet<String> = unlisted.map(told).collect();
    let idle = accepted.iter().filter(|entry| !lacks.iter().any(|lack| covers(entry, lack)));
    found.extend(idle.map(|entry| format!("`{}` of {} {IN_VAIN}", entry.feature, entry.package)));
    found.into_iter().collect()
}

fn tree(root: &Path, target: &str, scope: &[&str]) -> io::Result<FeatureSets> {
    let shaped = ["tree", "--prefix", "none", "--format", SHAPE, "--locked", "--offline", "--target", target];
    let output = answered(program("cargo").current_dir(root).args(shaped).args(scope), ANSWER)?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    Ok(held(&String::from_utf8_lossy(&output.stdout)))
}

fn surveyed(root: &Path, shipped: &[&str]) -> io::Result<Vec<Lack>> {
    let mut found = Vec::new();
    for target in BUILT_FOR {
        let whole = tree(root, target, &["--workspace", "--edges", WHOLE_EDGES])?;
        for program in shipped {
            let alone = tree(root, target, &["--package", program, "--edges", ALONE_EDGES])?;
            found.extend(lacks(&Built { program, target, whole: &whole, alone: &alone }));
        }
    }
    Ok(found)
}

#[must_use]
pub fn faults(root: &Path, shipped: &[&str]) -> Vec<String> {
    match surveyed(root, shipped) {
        Ok(lacks) => judged(&lacks, ACCEPTED),
        Err(error) => vec![format!("cargo cannot show the features of the workspace's crates: {error}")],
    }
}

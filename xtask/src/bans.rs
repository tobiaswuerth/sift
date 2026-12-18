use crate::sources::Source;

pub struct Ban {
    pub pattern: &'static str,
    pub within: &'static str,
    pub owners: &'static [&'static str],
    pub instead: &'static str,
}

const NO_IO: &str = "the core does no I/O: keep this in store or above";
const FILES: &str = "reach files through sift_store::Files or a Source";
const CONTAINED: &str = "this library is used only in the module that owns it";
const EDGE: &str = "the environment is read by the command line and passed in";

pub const BANS: &[Ban] = &[
    Ban { pattern: "std::fs", within: "crates/core/", owners: &[], instead: NO_IO },
    Ban { pattern: "std::io", within: "crates/core/", owners: &[], instead: NO_IO },
    Ban { pattern: "std::net", within: "crates/core/", owners: &[], instead: NO_IO },
    Ban { pattern: "std::env", within: "crates/core/", owners: &[], instead: NO_IO },
    Ban { pattern: "std::process", within: "crates/core/", owners: &[], instead: NO_IO },
    Ban { pattern: "std::thread", within: "crates/core/", owners: &[], instead: NO_IO },
    Ban { pattern: "SystemTime", within: "crates/core/", owners: &[], instead: NO_IO },
    Ban {
        pattern: "std::fs",
        within: "crates/",
        owners: &["crates/store/src/disk.rs", "crates/store/src/lock.rs", "crates/sync/src/folder.rs"],
        instead: FILES,
    },
    Ban {
        pattern: "Instant",
        within: "crates/",
        owners: &["crates/store/src/disk.rs"],
        instead: "time comes from a sift_core::time::Clock",
    },
    Ban {
        pattern: "std::thread",
        within: "crates/",
        owners: &["crates/sched/src/pool.rs"],
        instead: "work runs as units on the pool",
    },
    Ban {
        pattern: "std::env",
        within: "crates/",
        owners: &["crates/cli/src/", "crates/infer/src/main.rs"],
        instead: EDGE,
    },
    Ban { pattern: "blake3", within: "crates/", owners: &["crates/core/src/hash.rs"], instead: CONTAINED },
    Ban { pattern: "lz4_flex", within: "crates/", owners: &["crates/index/src/frames.rs"], instead: CONTAINED },
    Ban { pattern: "tokenizers", within: "crates/", owners: &["crates/model/src/tokens.rs"], instead: CONTAINED },
    Ban {
        pattern: "candle",
        within: "crates/",
        owners: &[
            "crates/infer/src/ops.rs",
            "crates/infer/src/weights.rs",
            "crates/infer/src/bert.rs",
            "crates/infer/src/decoder.rs",
            "crates/infer/src/encoder.rs",
            "crates/infer/src/loaded.rs",
            "crates/infer/src/serve.rs",
        ],
        instead: CONTAINED,
    },
    Ban { pattern: "mimalloc", within: "crates/", owners: &["crates/cli/src/main.rs"], instead: CONTAINED },
    Ban {
        pattern: "unicode_segmentation",
        within: "crates/",
        owners: &["crates/core/src/words.rs"],
        instead: CONTAINED,
    },
    Ban {
        pattern: "unicode_normalization",
        within: "crates/",
        owners: &["crates/core/src/words.rs"],
        instead: CONTAINED,
    },
    Ban {
        pattern: "serde_json",
        within: "crates/",
        owners: &[
            "crates/sync/src/records.rs",
            "crates/engine/src/json/",
            "crates/serve/src/json/",
            "crates/model/src/package.rs",
        ],
        instead: CONTAINED,
    },
];

#[must_use]
pub fn faults(sources: &[Source], bans: &[Ban]) -> Vec<String> {
    let mut found = Vec::new();
    for source in sources.iter().filter(|source| !source.test() && !source.support()) {
        for ban in bans.iter().filter(|ban| applies(ban, &source.path)) {
            for (number, _) in source.lines.iter().enumerate().filter(|(_, line)| line.contains(ban.pattern)) {
                found.push(format!("{}:{}: {}: {}", source.path, number + 1, ban.pattern, ban.instead));
            }
        }
    }
    found
}

fn applies(ban: &Ban, path: &str) -> bool {
    let owned = ban.owners.iter().any(|owner| *owner == path || (owner.ends_with('/') && path.starts_with(owner)));
    path.starts_with(ban.within) && !owned
}

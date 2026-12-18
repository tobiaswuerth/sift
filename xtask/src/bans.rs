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

const DROPPED: &str =
    "a result is acted on or passed on; where it cannot be (a teardown, a log line), the reviewer lists the file";

const CHECKED: &str = "product code returns an error where a check fails; assertions live in tests";

pub const BANS: &[Ban] = &[
    Ban { pattern: "assert!(", within: "crates/", owners: &[], instead: CHECKED },
    Ban { pattern: "assert_eq!(", within: "crates/", owners: &[], instead: CHECKED },
    Ban { pattern: "assert_ne!(", within: "crates/", owners: &[], instead: CHECKED },
    Ban {
        pattern: ".ok();",
        within: "crates/",
        owners: &[
            "crates/cli/src/main.rs",
            "crates/cli/src/settle.rs",
            "crates/encode/src/worker.rs",
            "crates/index/src/best.rs",
            "crates/index/src/snapshot.rs",
            "crates/infer/src/main.rs",
            "crates/infer/src/serve.rs",
            "crates/sched/src/pool.rs",
            "crates/serve/src/host.rs",
            "crates/serve/src/http.rs",
            "crates/serve/src/mcp.rs",
            "crates/store/src/spool.rs",
        ],
        instead: DROPPED,
    },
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

const WAITS: &str = "a test waits on a fake clock, or through the test kit's waits with a deadline";
const HATCH: &str = "a check is met, not switched off: ask the owner where one is truly wrong";
const START: &[&str] = &["crates/cli/src/start.rs"];

const REACH: &str = "a test reaches only temporary folders of its own and the fakes of the test kit";
const HOMED: &str =
    "a test points a program at a home only through sift_testkit::homes, which keeps it in a temporary folder";
const HOMES: &[&str] = &["crates/testkit/src/homes.rs"];

pub const CODE_BANS: &[Ban] =
    &[Ban { pattern: "#[test]", within: "crates/", owners: &[], instead: "a test lives under tests/" }];

pub const TRIAL_BANS: &[Ban] = &[
    Ban { pattern: "APPDATA", within: "crates/", owners: HOMES, instead: HOMED },
    Ban { pattern: "USERPROFILE", within: "crates/", owners: HOMES, instead: HOMED },
    Ban { pattern: "\"HOME\"", within: "crates/", owners: HOMES, instead: HOMED },
    Ban { pattern: "XDG_", within: "crates/", owners: HOMES, instead: HOMED },
    Ban { pattern: "SIFT4_HOME", within: "crates/", owners: HOMES, instead: HOMED },
    Ban { pattern: "env_clear", within: "crates/", owners: HOMES, instead: HOMED },
    Ban { pattern: "env_remove", within: "crates/", owners: HOMES, instead: HOMED },
    Ban { pattern: "home_dir", within: "crates/", owners: &[], instead: REACH },
    Ban { pattern: "\"C:", within: "crates/", owners: &[], instead: REACH },
    Ban { pattern: "\"D:", within: "crates/", owners: &[], instead: REACH },
    Ban { pattern: "\"/home/", within: "crates/", owners: &[], instead: REACH },
    Ban { pattern: "\"/Users/", within: "crates/", owners: &[], instead: REACH },
    Ban { pattern: "\"/mnt/", within: "crates/", owners: &[], instead: REACH },
];

pub const TEST_BANS: &[Ban] = &[
    Ban { pattern: "sleep(", within: "", owners: &[], instead: WAITS },
    Ban { pattern: "Instant::now", within: "", owners: &[], instead: WAITS },
    Ban { pattern: "SystemTime::now", within: "", owners: &[], instead: WAITS },
    Ban { pattern: "#[ignore", within: "", owners: &[], instead: "a test runs or is removed" },
    Ban {
        pattern: "#[should_panic",
        within: "",
        owners: &[],
        instead: "the code does not panic: assert the error it returns",
    },
];

pub const HATCHES: &[Ban] = &[
    Ban { pattern: "#[allow", within: "crates/", owners: &[], instead: HATCH },
    Ban { pattern: "#![allow", within: "crates/", owners: &[], instead: HATCH },
    Ban { pattern: "#[expect", within: "crates/", owners: START, instead: HATCH },
    Ban { pattern: "#![expect", within: "crates/", owners: &[], instead: HATCH },
    Ban { pattern: "cfg_attr(", within: "crates/", owners: &[], instead: HATCH },
    Ban { pattern: "#[rustfmt::skip", within: "crates/", owners: &[], instead: HATCH },
    Ban { pattern: "mutants::skip", within: "crates/", owners: &[], instead: HATCH },
    Ban { pattern: "coverage(off)", within: "crates/", owners: &[], instead: HATCH },
    Ban { pattern: "#[path", within: "crates/", owners: &[], instead: "a module lies where its name says" },
    Ban { pattern: "#[cfg(test)]", within: "crates/", owners: &[], instead: "tests live under tests/" },
    Ban {
        pattern: "unsafe",
        within: "crates/",
        owners: START,
        instead: "the one unsafe block starts the engine on Windows: nothing else needs one",
    },
];

pub const CONDITIONS: &[&str] = &["#[cfg(windows)]", "#[cfg(not(windows))]", "#[cfg(unix)]", "#[cfg(not(unix))]"];
const CONDITION: &str = "code is compiled on every platform, or on one named: windows, unix";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Product,
    Code,
    Tests,
    Trials,
    All,
}

#[must_use]
pub fn faults(sources: &[Source], bans: &[Ban], scope: Scope) -> Vec<String> {
    let scoped = |source: &&Source| match scope {
        Scope::Product => !source.test() && !source.support(),
        Scope::Code => !source.test(),
        Scope::Tests => source.test(),
        Scope::Trials => source.test() || source.support(),
        Scope::All => true,
    };
    let mut found = Vec::new();
    for source in sources.iter().filter(scoped) {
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

#[must_use]
pub fn conditions(sources: &[Source]) -> Vec<String> {
    let mut found = Vec::new();
    for source in sources.iter().filter(|source| source.path.starts_with("crates/")) {
        for (number, line) in source.lines.iter().enumerate() {
            let line = line.trim();
            let conditional = line.starts_with("#[cfg(") || line.starts_with("#![cfg(");
            if conditional && !CONDITIONS.contains(&line) {
                found.push(format!("{}:{}: {line}: {CONDITION}", source.path, number + 1));
            }
        }
    }
    found
}

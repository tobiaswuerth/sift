use crate::layers::{ORDER, Package};

pub struct Approved {
    pub name: &'static str,
    pub users: &'static [&'static str],
}

const HOUSE: &str = "sift-";
const ANY: &[&str] = &["*"];

pub struct Approvals<'a> {
    pub shipped: &'a [Approved],
    pub tested: &'a [Approved],
}

pub const APPROVED: &Approvals<'static> = &Approvals { shipped: SHIPPED, tested: TESTED };

const SHIPPED: &[Approved] = &[
    Approved { name: "anstyle-query", users: &["sift-cli"] },
    Approved { name: "aws-lc-rs", users: &["sift-fetch", "sift-testkit"] },
    Approved { name: "blake3", users: &["sift-core", "xtask"] },
    Approved { name: "cfb", users: &["sift-convert"] },
    Approved { name: "encoding_rs", users: &["sift-convert"] },
    Approved { name: "flate2", users: &["sift-convert", "sift-fetch"] },
    Approved { name: "mail-parser", users: &["sift-convert"] },
    Approved { name: "pdfium-render", users: &["sift-convert"] },
    Approved { name: "gif", users: &["sift-convert"] },
    Approved { name: "image-webp", users: &["sift-convert"] },
    Approved { name: "png", users: &["sift-convert"] },
    Approved { name: "tiff", users: &["sift-convert"] },
    Approved { name: "zune-core", users: &["sift-convert"] },
    Approved { name: "zune-jpeg", users: &["sift-convert"] },
    Approved { name: "ort", users: &["sift-infer"] },
    Approved { name: "clap", users: &["sift-cli", "sift-infer"] },
    Approved { name: "fs4", users: &["sift-store"] },
    Approved { name: "getrandom", users: &["sift-engine"] },
    Approved { name: "http-body-util", users: &["sift-reach", "sift-serve"] },
    Approved { name: "hyper", users: &["sift-reach", "sift-serve"] },
    Approved { name: "hyper-util", users: &["sift-reach", "sift-serve"] },
    Approved { name: "libm", users: &["sift-infer"] },
    Approved { name: "mimalloc", users: &["sift-cli"] },
    Approved { name: "mzstd", users: &["sift-index"] },
    Approved { name: "proc-macro2", users: &["xtask"] },
    Approved { name: "quick-xml", users: &["sift-convert"] },
    Approved { name: "quote", users: &["xtask"] },
    Approved { name: "rustls", users: &["sift-testkit", "sift-tls"] },
    Approved { name: "rustls-native-certs", users: &["sift-tls"] },
    Approved { name: "saphyr-parser", users: &["sift-core"] },
    Approved { name: "serde", users: &["sift-convert", "sift-engine", "sift-serve"] },
    Approved {
        name: "serde_json",
        users: &["sift-convert", "sift-engine", "sift-model", "sift-serve", "sift-sync", "xtask"],
    },
    Approved { name: "syn", users: &["xtask"] },
    Approved { name: "tokenizers", users: &["sift-model"] },
    Approved { name: "tokio", users: &["sift-reach", "sift-serve"] },
    Approved { name: "tokio-rustls", users: &["sift-reach", "sift-serve"] },
    Approved { name: "toml", users: &["sift-engine", "xtask"] },
    Approved { name: "toml_edit", users: &["sift-engine"] },
    Approved { name: "unicode-normalization", users: &["sift-core"] },
    Approved { name: "unicode-segmentation", users: &["sift-core"] },
    Approved { name: "windows-sys", users: &["sift-start"] },
    Approved { name: "zip", users: &["sift-convert"] },
];

const TESTED: &[Approved] = &[
    Approved { name: "ruzstd", users: &["sift-index"] },
    Approved { name: "serde_json", users: &["sift-cli"] },
    Approved { name: "tempfile", users: ANY },
    Approved { name: "tokio-rustls", users: &["sift-fetch"] },
];

const UNAPPROVED: &str =
    "is not approved for it: the owner approves a dependency, and the reviewer lists it in xtask/src/approved.rs";
const TESTED_ALONE: &str =
    "is approved for its tests alone: keep it among the dev-dependencies, or the owner approves it for what is shipped";

fn allows(list: &[Approved], need: &str, user: &str) -> bool {
    list.iter().any(|approved| approved.name == need && (approved.users == ANY || approved.users.contains(&user)))
}

#[must_use]
pub fn faults(packages: &[Package], approved: &Approvals<'_>) -> Vec<String> {
    let member = |need: &str| packages.iter().any(|package| package.name == need);
    let foreign = |need: &&String| !(need.starts_with(HOUSE) && member(need));
    let mut found = Vec::new();
    for package in packages {
        let user = package.name.as_str();
        let mut named = |need: &str, why: &str| found.push(format!("{user} depends on {need}, which {why}"));
        for need in package.needs.iter().filter(foreign).filter(|need| !allows(approved.shipped, need, user)) {
            named(need, if allows(approved.tested, need, user) { TESTED_ALONE } else { UNAPPROVED });
        }
        let either = |need: &&String| allows(approved.shipped, need, user) || allows(approved.tested, need, user);
        for need in package.borrowed.iter().filter(foreign).filter(|need| !either(need)) {
            named(need, UNAPPROVED);
        }
    }
    found
}

fn idling(packages: &[Package], list: &[Approved], needs: fn(&Package) -> &[String]) -> Vec<String> {
    let whole = ORDER.iter().all(|layer| packages.iter().any(|package| package.name == *layer));
    let mut found = Vec::new();
    for approved in list {
        let wants = |package: &&Package| needs(package).iter().any(|need| need == approved.name);
        let users = packages.iter().filter(|package| approved.users.contains(&package.name.as_str()));
        let idle = users.filter(|package| !wants(package));
        found.extend(idle.map(|package| format!("{} is approved for {}", package.name, approved.name)));
        let member = |user: &&&str| packages.iter().any(|package| package.name == **user);
        let strangers = approved.users.iter().filter(|user| whole && approved.users != ANY && !member(user));
        let named =
            strangers.map(|user| format!("{user}, no member of the workspace, is approved for {}", approved.name));
        found.extend(named);
        if whole && approved.users == ANY && !packages.iter().any(|package| wants(&package)) {
            found.push(format!("every crate is approved for {}", approved.name));
        }
    }
    found
}

#[must_use]
pub fn idle(packages: &[Package], approved: &Approvals<'_>) -> Vec<String> {
    let listed = |found: Vec<String>, list: &str| {
        let advice = format!("in the list {list} of xtask/src/approved.rs and does not need it: take it off");
        found.into_iter().map(|said| format!("{said} {advice}")).collect::<Vec<String>>()
    };
    let shipped = idling(packages, approved.shipped, |package| &package.needs);
    let tested = idling(packages, approved.tested, |package| &package.borrowed);
    [listed(shipped, "SHIPPED"), listed(tested, "TESTED")].concat()
}

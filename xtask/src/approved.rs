use crate::layers::Package;

pub struct Approved {
    pub name: &'static str,
    pub users: &'static [&'static str],
}

const ANY: &[&str] = &["*"];

pub const APPROVED: &[Approved] = &[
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
    Approved { name: "mimalloc", users: &["sift-cli"] },
    Approved { name: "mzstd", users: &["sift-index"] },
    Approved { name: "proc-macro2", users: &["xtask"] },
    Approved { name: "quick-xml", users: &["sift-convert"] },
    Approved { name: "quote", users: &["xtask"] },
    Approved { name: "ruzstd", users: &["sift-index"] },
    Approved { name: "rustls", users: &["sift-testkit", "sift-tls"] },
    Approved { name: "rustls-native-certs", users: &["sift-tls"] },
    Approved { name: "saphyr-parser", users: &["sift-core"] },
    Approved { name: "serde", users: &["sift-convert", "sift-engine", "sift-model", "sift-serve", "sift-sync"] },
    Approved {
        name: "serde_json",
        users: &["sift-cli", "sift-convert", "sift-engine", "sift-model", "sift-serve", "sift-sync", "xtask"],
    },
    Approved { name: "syn", users: &["xtask"] },
    Approved { name: "tempfile", users: ANY },
    Approved { name: "tokenizers", users: &["sift-model"] },
    Approved { name: "tokio", users: &["sift-reach", "sift-serve"] },
    Approved { name: "tokio-rustls", users: &["sift-fetch", "sift-reach", "sift-serve"] },
    Approved { name: "toml", users: &["sift-engine", "xtask"] },
    Approved { name: "toml_edit", users: &["sift-engine"] },
    Approved { name: "unicode-normalization", users: &["sift-core"] },
    Approved { name: "unicode-segmentation", users: &["sift-core"] },
    Approved { name: "windows-sys", users: &["sift-start"] },
    Approved { name: "zip", users: &["sift-convert"] },
];

#[must_use]
pub fn faults(packages: &[Package], approved: &[Approved]) -> Vec<String> {
    let mut found = Vec::new();
    for package in packages {
        let foreign = package.needs.iter().chain(&package.borrowed).filter(|need| !need.starts_with("sift-"));
        for need in foreign {
            let allowed = approved
                .iter()
                .find(|approved| approved.name == need)
                .is_some_and(|approved| approved.users == ANY || approved.users.contains(&package.name.as_str()));
            if !allowed {
                let advice = "the owner approves a dependency, and the reviewer lists it in xtask/src/approved.rs";
                found.push(format!("{} depends on {need}, which is not approved for it: {advice}", package.name));
            }
        }
    }
    found
}

use std::collections::BTreeMap;
use std::fmt;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use sift_model::libraries::ModelRoute;

use crate::fault::Fault;
use crate::tuning::Tuning;

pub const NO_COLLECTION: &str = "there is no collection yet: add one with `sift add NAME FOLDER`";
const MOST_NAME: usize = 64;
pub const MASKED: &str = "redacted";

#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Secret(String);

impl Secret {
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(MASKED)
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(MASKED)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub address: String,
    pub token: Secret,
    pub collection: String,
    pub certificate: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Folder(PathBuf),
    Remote(Remote),
}

impl Origin {
    #[must_use]
    pub fn folder(&self) -> Option<&Path> {
        match self {
            Self::Folder(folder) => Some(folder),
            Self::Remote(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerAt {
    pub token: Secret,
    pub address: String,
}

impl WorkerAt {
    pub fn parse(written: &str) -> Result<Self, Fault> {
        match written.rsplit_once('@') {
            Some((token, address)) if !token.is_empty() && !address.is_empty() => {
                Ok(Self { token: Secret::new(token), address: address.to_owned() })
            }
            _ => {
                let masked = |(_, address): (&str, &str)| format!("{MASKED}@{address}");
                let bare = || if plain_address(written) { written.to_owned() } else { MASKED.to_owned() };
                let shown = written.rsplit_once('@').map_or_else(bare, masked);
                Err(Fault::Refused(format!("`{shown}` names no worker: write it as token@host:port")))
            }
        }
    }

    #[must_use]
    pub fn written(&self) -> String {
        format!("{}@{}", self.token.as_str(), self.address)
    }
}

fn plain_address(written: &str) -> bool {
    written.split_once(':').is_some_and(|(_, port)| port.parse::<u16>().is_ok())
}

pub(crate) const NONE: &str = "none";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum ModelChoice {
    #[default]
    Open,
    Without,
    Package(PathBuf),
}

impl ModelChoice {
    #[must_use]
    pub const fn package(&self) -> Option<&PathBuf> {
        match self {
            Self::Open | Self::Without => None,
            Self::Package(folder) => Some(folder),
        }
    }

    pub(crate) fn written(&self) -> Option<&Path> {
        match self {
            Self::Open => None,
            Self::Without => Some(Path::new(NONE)),
            Self::Package(folder) => Some(folder),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Config {
    pub model: ModelChoice,
    pub worker: Option<WorkerAt>,
    pub worker_certificate: Option<PathBuf>,
    pub ranker: ModelChoice,
    pub ranker_worker: Option<WorkerAt>,
    pub ranker_certificate: Option<PathBuf>,
    pub reader: ModelChoice,
    pub reader_worker: Option<WorkerAt>,
    pub reader_certificate: Option<PathBuf>,
    pub listen: Option<String>,
    pub certificate: Option<PathBuf>,
    pub key: Option<PathBuf>,
    pub runtime: Option<PathBuf>,
    pub route: Option<ModelRoute>,
    pub threads: Option<NonZeroU32>,
    pub tuning: Tuning,
    pub collections: BTreeMap<String, Origin>,
    pub dimensions: BTreeMap<String, u32>,
}

fn device(name: &str) -> bool {
    let numbered =
        |prefix: &str| name.strip_prefix(prefix).is_some_and(|rest| matches!(rest.as_bytes(), [b'1'..=b'9']));
    matches!(name, "con" | "prn" | "aux" | "nul") || numbered("com") || numbered("lpt")
}

impl Config {
    pub fn retarget(&mut self, name: &str, folder: &Path) -> Result<(), Fault> {
        check_name(name)?;
        let origin =
            self.collections.get_mut(name).ok_or_else(|| Fault::Refused(format!("there is no collection `{name}`")))?;
        match origin {
            Origin::Folder(held) => {
                *held = folder.to_path_buf();
                Ok(())
            }
            Origin::Remote(_) => Err(Fault::Refused(format!(
                "the collection `{name}` has a remote source: move changes a folder source only"
            ))),
        }
    }
}

fn check_label(name: &str, kind: &str) -> Result<(), Fault> {
    let letters = name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || b"-_".contains(&byte));
    let leading = name.bytes().next().is_some_and(|byte| byte.is_ascii_alphanumeric());
    if device(name) {
        return Err(Fault::Refused(format!(
            "`{name}` names a device on Windows, so no store can be made for it: pick another name"
        )));
    }
    if letters && leading && name.len() <= MOST_NAME {
        Ok(())
    } else {
        Err(Fault::Refused(format!(
            "`{name}` cannot name a {kind}: use up to {MOST_NAME} lower-case letters, digits, - and _, starting \
             with a letter or digit"
        )))
    }
}

#[must_use]
pub fn unknown(name: &str, known: &[&str]) -> Fault {
    Fault::Misasked(if known.is_empty() {
        NO_COLLECTION.to_owned()
    } else {
        format!("there is no collection `{name}`: the collections are {}", known.join(", "))
    })
}

pub fn check_name(name: &str) -> Result<(), Fault> {
    check_label(name, "collection")
}

pub fn check_token_name(name: &str) -> Result<(), Fault> {
    check_label(name, "token")
}

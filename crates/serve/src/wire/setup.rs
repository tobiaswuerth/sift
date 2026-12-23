use serde::Serialize;
use serde_json::json;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupState {
    Kept,
    Wanted,
    Added,
    Set,
    Brought,
    Declined,
    Failed,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum SetupStep<'a> {
    Collection {
        name: &'a str,
        source: &'a str,
        state: SetupState,
    },
    Route {
        route: &'a str,
        state: SetupState,
    },
    Download {
        package: &'a str,
        publisher: &'a str,
        page: &'a str,
        bytes: u64,
        licence: &'a str,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
    },
    Model {
        package: Option<&'a str>,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
    },
    Ranker {
        package: Option<&'a str>,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
    },
    Sync {
        collections: &'a [String],
        added: u64,
        failures: u64,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
    },
    Start {
        package: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        device: Option<&'a str>,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
    },
    Ready {
        ready: bool,
        missing: &'a [String],
        next: Option<&'a str>,
    },
}

impl SetupStep<'_> {
    #[must_use]
    pub fn line(&self) -> String {
        json!(self).to_string()
    }
}

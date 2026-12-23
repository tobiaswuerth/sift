use serde::Serialize;
use serde_json::json;

pub const ADVISED: &str = "`sift ";
pub const HOMED: &str = "--home ";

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
pub struct LicenceShown<'a> {
    pub name: &'a str,
    pub publisher: &'a str,
    pub page: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub package: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remark: Option<&'a str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum SetupStep<'a> {
    Collection {
        name: &'a str,
        source: &'a str,
        state: SetupState,
    },
    Libraries {
        route: &'a str,
        bytes: u64,
        disk: u64,
        licences: &'a [LicenceShown<'a>],
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
    },
    Route {
        route: &'a str,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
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
    Licence {
        #[serde(flatten)]
        licence: LicenceShown<'a>,
        text: Option<&'a str>,
    },
    Ready {
        ready: bool,
        missing: &'a [String],
        next: Option<&'a str>,
    },
}

impl SetupStep<'_> {
    #[must_use]
    pub fn line(&self, invoked: &str) -> String {
        let quoted = json!(invoked).to_string();
        let bare = quoted.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')).unwrap_or(invoked);
        led(&json!(self).to_string(), bare)
    }
}

#[must_use]
pub fn led(told: &str, invoked: &str) -> String {
    let mut calls = told.split(ADVISED);
    let opening = calls.next().unwrap_or_default().to_owned();
    calls.fold(
        opening,
        |led, call| {
            if call.starts_with(HOMED) { led + ADVISED + call } else { format!("{led}`{invoked} {call}") }
        },
    )
}

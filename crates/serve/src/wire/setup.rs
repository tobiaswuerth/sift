use serde::Serialize;
use serde_json::json;

pub const ADVISED: &str = "`sift ";
pub const HOMED: &str = "--home ";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SetupState {
    Kept,
    Wanted,
    Set,
    Brought,
    Failed,
    Awaited,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "lowercase")]
pub enum SetupStep<'a> {
    Home {
        folder: &'a str,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<&'a str>,
    },
    Libraries {
        route: &'a str,
        bytes: u64,
        disk: u64,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        elapsed_ms: Option<u64>,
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
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        elapsed_ms: Option<u64>,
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
    Start {
        package: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        device: Option<&'a str>,
        state: SetupState,
        #[serde(skip_serializing_if = "Option::is_none")]
        elapsed_ms: Option<u64>,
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

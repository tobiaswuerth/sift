use serde::{Deserialize, Serialize};
use sift_engine::reply::{SettingChanged, SettingsShown};

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct ChangedBody {
    key: String,
    value: String,
    default: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub(crate) struct SettingsBody {
    file: String,
    changed: Vec<ChangedBody>,
}

pub(crate) fn settings_body(shown: &SettingsShown) -> SettingsBody {
    let changed = shown.changed.iter().map(|one| ChangedBody {
        key: one.key.clone(),
        value: one.value.clone(),
        default: one.default.clone(),
    });
    SettingsBody { file: shown.file.clone(), changed: changed.collect() }
}

pub(crate) fn settings_told(body: SettingsBody) -> SettingsShown {
    let changed =
        body.changed.into_iter().map(|one| SettingChanged { key: one.key, value: one.value, default: one.default });
    SettingsShown { file: body.file, changed: changed.collect() }
}

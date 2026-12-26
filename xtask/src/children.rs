use std::ffi::OsStr;
use std::process::Command;

pub const REPOSITORY_NAMING: &[&str] = &[
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CONFIG",
    "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT",
    "GIT_OBJECT_DIRECTORY",
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_GRAFT_FILE",
    "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_REPLACE_REF_BASE",
    "GIT_PREFIX",
    "GIT_SHALLOW_FILE",
    "GIT_COMMON_DIR",
];
pub const REPOSITORY_READERS: &[&str] = &["git", "gitleaks"];
pub const TURN_ABOVE: &str = "SIFT_GATE_TURN";
pub const TELEMETRY_SWITCH: &str = "ORT_DISABLE_TELEMETRY";
pub const TURNED_OFF: &str = "1";
pub const BUILD_FOLDER: &str = "CARGO_TARGET_DIR";
pub const FLAGS_VARIABLE: &str = "CARGO_ENCODED_RUSTFLAGS";
pub const FLAGS: &[&str] = &["--cfg", "mail_parser_checked_str"];
const BETWEEN_FLAGS: &str = "\u{1f}";

#[must_use]
pub fn program(name: impl AsRef<OsStr>) -> Command {
    let name = name.as_ref();
    let mut command = Command::new(name);
    command.env_remove(TURN_ABOVE).env(TELEMETRY_SWITCH, TURNED_OFF).env(FLAGS_VARIABLE, FLAGS.join(BETWEEN_FLAGS));
    let reads = REPOSITORY_READERS.iter().any(|reader| name == *reader);
    for variable in REPOSITORY_NAMING.iter().filter(|_| !reads) {
        command.env_remove(variable);
    }
    command
}

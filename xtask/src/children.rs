use std::ffi::{OsStr, OsString};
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

pub const CHANNEL: &str = "1.100.1";
const TOOLCHAIN: &str = "RUSTUP_TOOLCHAIN";
pub const OWN_CRYPTOGRAPHY: &str = "AWS_LC_SYS_USE_SYSTEM";
pub const FROM_SOURCE: &str = "0";
pub const REPLACEMENT_SWITCH: &str = "GIT_NO_REPLACE_OBJECTS";
pub const SWAYING: &[&str] = &[
    "ARFLAGS",
    "AR_",
    "AWS_LC_SYS",
    "CARGO",
    "__CARGO",
    "CC_",
    "CFLAGS",
    "CLIPPY",
    "CPPFLAGS",
    "CRATE_CC",
    "CXXFLAGS",
    "CXX_",
    "GITLEAKS",
    "HOST_",
    "LLVM_COV",
    "LLVM_PROFDATA",
    "NEXTEST",
    "RANLIB_",
    "RUSTC",
    "RUSTDOC",
    "RUSTFLAGS",
    "RUSTFMT",
    "RUST_",
    "SIFT",
    "TARGET_",
    "VSCMD_",
];
pub const SWAYING_ALONE: &[&str] = &[
    "AR",
    "CC",
    "CL",
    "CPATH",
    "CPLUS_INCLUDE_PATH",
    "CXX",
    "C_INCLUDE_PATH",
    "INCLUDE",
    "LIB",
    "LIBPATH",
    "LIBRARY_PATH",
    "LINK",
    "RANLIB",
    "VCINSTALLDIR",
    "VCTOOLSINSTALLDIR",
    "VCTOOLSVERSION",
    "VISUALSTUDIOVERSION",
    "VSINSTALLDIR",
    "WINDOWSSDKDIR",
    "WINDOWSSDKVERSION",
    "_CL_",
    "_LINK_",
];
pub const HARMLESS: &[&str] = &[
    "CARGO_BUILD_JOBS",
    "CARGO_HOME",
    "CARGO_HTTP_",
    "CARGO_NET_GIT_FETCH_WITH_CLI",
    "CARGO_NET_RETRY",
    "CARGO_NET_SSH_",
    "CARGO_TARGET_DIR",
    "CARGO_TERM_",
    "NEXTEST_TEST_THREADS",
];

fn sways(variable: &OsStr) -> bool {
    let named = variable.to_string_lossy().to_uppercase();
    let begins = |families: &[&str]| families.iter().any(|family| named.starts_with(family));
    (begins(SWAYING) || SWAYING_ALONE.contains(&named.as_str())) && !begins(HARMLESS)
}

#[must_use]
pub fn flags(more: &[String]) -> String {
    let own = FLAGS.iter().map(|flag| (*flag).to_owned());
    own.chain(more.iter().cloned()).collect::<Vec<_>>().join(BETWEEN_FLAGS)
}

#[must_use]
pub fn program(name: impl AsRef<OsStr>) -> Command {
    started(name, std::env::vars_os().map(|(variable, _)| variable))
}

#[must_use]
pub fn started(name: impl AsRef<OsStr>, inherited: impl Iterator<Item = OsString>) -> Command {
    let name = name.as_ref();
    let mut command = Command::new(name);
    for variable in inherited.filter(|variable| sways(variable)) {
        command.env_remove(variable);
    }
    command.env(TOOLCHAIN, CHANNEL);
    command.env_remove(TURN_ABOVE).env(TELEMETRY_SWITCH, TURNED_OFF).env(FLAGS_VARIABLE, flags(&[]));
    command.env(OWN_CRYPTOGRAPHY, FROM_SOURCE);
    let reads = REPOSITORY_READERS.iter().any(|reader| name == *reader);
    for variable in REPOSITORY_NAMING.iter().filter(|_| !reads) {
        command.env_remove(variable);
    }
    command.env(REPLACEMENT_SWITCH, TURNED_OFF);
    command
}

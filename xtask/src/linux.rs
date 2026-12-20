use std::path::Path;
use std::process::Command;

use crate::processes::{PROFILES, guarded};
use crate::tools::PINNED;

const LINUX_TOOLS: &[&str] = &["cargo-nextest", "cargo-llvm-cov", "cargo-mutants"];

#[must_use]
pub fn settled(folder: &str, runtime: Option<&str>) -> String {
    let library = runtime.map_or_else(String::new, |runtime| format!(" ORT_DYLIB_PATH='{runtime}'"));
    let (profiles, pattern) = (PROFILES.name, PROFILES.value);
    format!(
        "export PATH=\"$HOME/.cargo/bin:$PATH\" CARGO_TARGET_DIR=\"$HOME/.cache/sift4-target\" CLIPPY_CONF_DIR='{folder}' CARGO_ENCODED_RUSTFLAGS= RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= {profiles}='{pattern}'{library}"
    )
}

#[must_use]
pub fn pinned() -> String {
    let used = PINNED.iter().filter(|tool| LINUX_TOOLS.iter().any(|name| tool.version.starts_with(name)));
    let checks = used.map(|tool| {
        let (program, arguments, version) = (tool.program, tool.arguments.join(" "), tool.version);
        format!("{{ {program} {arguments} | head -n 1 | grep -qwF '{version}' || {{ echo '{version} is not installed in WSL: {}'; exit 1; }}; }}", tool.install)
    });
    checks.collect::<Vec<_>>().join(" && ")
}

pub struct Linux<'a> {
    pub root: &'a Path,
    pub host: &'a str,
    pub program: &'a str,
    pub runtime: Option<&'a str>,
}

pub const NATIVE: &str = "pass: this host runs Linux, so the steps lint and tests cover it";
pub const UNMOUNTED: &str = "the Linux step runs lint and tests in WSL, for a workspace on a Windows drive";

#[must_use]
pub fn mounted(root: &Path) -> Option<String> {
    let text = root.to_string_lossy().replace('\\', "/");
    let (drive, rest) = text.split_once(":/")?;
    let single = drive.len() == 1 && drive.chars().all(|letter| letter.is_ascii_alphabetic());
    single.then(|| format!("/mnt/{}/{rest}", drive.to_lowercase()))
}

pub fn on_linux(linux: &Linux<'_>, say: &mut dyn FnMut(&str)) -> bool {
    if linux.host == "linux" {
        say(NATIVE);
        return true;
    }
    let Some(folder) = mounted(linux.root) else {
        say(UNMOUNTED);
        return false;
    };
    let script = format!(
        "{} && cd '{folder}' && {} && cargo clippy --workspace --all-targets --locked && cargo xtask gate tests && cargo build --locked --package sift-infer --bin sift-model && cargo xtask mutants unix",
        settled(&folder, linux.runtime),
        pinned()
    );
    let mut command = Command::new(linux.program);
    command.args(["-e", "bash", "--noprofile", "--norc", "-c", &script]);
    guarded(&mut command, linux.root, say)
}

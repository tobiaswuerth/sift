use std::path::Path;
use std::process::Command;

use crate::children::{
    self, BUILD_FOLDER, FLAGS, FLAGS_VARIABLE, FROM_SOURCE, HARMLESS, OWN_CRYPTOGRAPHY, SWAYING, SWAYING_ALONE,
    TELEMETRY_SWITCH, TURN_ABOVE, TURNED_OFF,
};
use crate::grounds::{GIT_FOLDER, pointed};
use crate::processes::{PROFILES, guarded};
use crate::seal::hashed;
use crate::tools::{LIBRARIES, PINNED, Pinned};
use crate::turns::Above;
use crate::waits::DAY;

pub const UNJUDGED_SETTINGS: &str = "is a cargo configuration that the Linux step does not judge, and it may change what is \
                            built there: remove it";
const LINUX_TOOLS: &[&str] =
    &["rustc", "cargo 1", "clippy", "cargo-nextest", "cargo-llvm-cov", "cargo-mutants", "cargo-vet"];

#[must_use]
pub fn cleared() -> String {
    let patterns =
        |names: &[&str], ending: &str| names.iter().map(|name| format!("{name}{ending}")).collect::<Vec<_>>();
    let kept = patterns(HARMLESS, "*").join("|");
    let gone = [patterns(SWAYING, "*"), patterns(SWAYING_ALONE, ""), vec!["RUSTUP_TOOLCHAIN".to_owned()]].concat();
    format!(
        "for each in $(compgen -e); do case \"$each\" in {kept}) ;; {}) unset \"$each\";; esac; done",
        gone.join("|")
    )
}

#[must_use]
pub fn unswayed(folder: &str) -> String {
    format!(
        "{{ judge() {{ for name in config.toml config; do if [ -e \"$1/$name\" ]; then echo \"$1/$name {UNJUDGED_SETTINGS}\"; \
         exit 1; fi; done; }}; judge \"${{CARGO_HOME:-$HOME/.cargo}}\"; at={}; while [ \"$at\" != / ]; do at=$(dirname \
         \"$at\"); judge \"$at/.cargo\"; done; }}",
        quoted(folder)
    )
}

#[must_use]
pub fn settled(folder: &str, libraries: &[Exported]) -> String {
    let named = libraries.iter().map(|library| format!(" {}={}", library.variable, quoted(&library.path)));
    let library: String = named.collect();
    let (profiles, pattern) = (PROFILES.name, PROFILES.value);
    let flags = FLAGS.join("\\x1f");
    let (tree, place) = (hashed(folder.as_bytes()), quoted(folder));
    format!(
        "{} && {} && export PATH=\"$HOME/.cargo/bin:$PATH\" {BUILD_FOLDER}=\"$HOME/.cache/sift4-target-{tree}\" \
         CLIPPY_CONF_DIR={place} {FLAGS_VARIABLE}=$'{flags}' RUSTC_WRAPPER= RUSTC_WORKSPACE_WRAPPER= \
         {profiles}='{pattern}' {TELEMETRY_SWITCH}={TURNED_OFF} {OWN_CRYPTOGRAPHY}={FROM_SOURCE}{library}",
        cleared(),
        unswayed(folder)
    )
}

#[must_use]
pub fn pinned() -> String {
    let used = PINNED.iter().filter(|tool| LINUX_TOOLS.iter().any(|name| tool.version.starts_with(name)));
    used.map(checked).collect::<Vec<_>>().join(" && ")
}

#[must_use]
pub fn checked(tool: &Pinned) -> String {
    let (program, arguments, version) = (tool.program, tool.arguments.join(" "), tool.version);
    format!(
        "case \" $({program} {arguments} | head -n 1) \" in *' {version} '*) ;; *) echo \"{version} is not installed in WSL ($WSL_DISTRO_NAME): {}\"; exit 1;; esac",
        tool.install
    )
}

#[must_use]
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[must_use]
pub fn libraries(named: &dyn Fn(&str) -> Option<String>) -> Vec<Exported> {
    let exported = LIBRARIES
        .iter()
        .filter_map(|paired| Some(Exported { variable: paired.here.variable, path: named(paired.linux.variable)? }));
    exported.collect()
}

pub struct Exported {
    pub variable: &'static str,
    pub path: String,
}

pub struct Linux<'a> {
    pub root: &'a Path,
    pub host: &'a str,
    pub program: &'a str,
    pub libraries: &'a [Exported],
}

#[must_use]
pub fn handed(above: &Above) -> Option<Exported> {
    mounted(&above.record).map(|record| Exported { variable: TURN_ABOVE, path: above.told(&record) })
}

pub const NATIVE: &str = "pass: this host runs Linux, so the steps lint, tests, package, packaged and mutants cover it";
pub const UNMOUNTED: &str =
    "the Linux step runs lint, tests, package, packaged and mutants in WSL, for a workspace on a Windows drive";

#[must_use]
pub fn mounted(root: &Path) -> Option<String> {
    let text = root.to_string_lossy().replace('\\', "/");
    let (drive, rest) = text.split_once(":/")?;
    let single = drive.len() == 1 && drive.chars().all(|letter| letter.is_ascii_alphabetic());
    single.then(|| format!("/mnt/{}/{rest}", drive.to_lowercase()))
}

pub const FOREIGN: &str = "the Linux step cannot run in a worktree that Windows made: its .git file names a path of Windows, \
                           which git inside WSL cannot follow: run it in the main checkout";

#[must_use]
pub fn script(folder: &str, libraries: &[Exported]) -> String {
    format!(
        "{} && cd {} && {} && cargo clippy --workspace --all-targets --locked && cargo xtask gate tests package packaged && cargo build --locked --package sift-infer --bin sift-model --package sift-convert --bin sift-convert && cargo xtask mutants unix",
        settled(folder, libraries),
        quoted(folder),
        pinned()
    )
}

#[must_use]
pub fn call(linux: &Linux<'_>, folder: &str) -> Command {
    let mut command = children::program(linux.program);
    command.args(["-e", "bash", "--noprofile", "--norc", "-c", &script(folder, linux.libraries)]);
    command
}

pub fn on_linux(linux: &Linux<'_>, say: &mut dyn FnMut(&str)) -> bool {
    if linux.host == "linux" {
        say(NATIVE);
        return true;
    }
    if pointed(&linux.root.join(GIT_FOLDER)).is_ok_and(|named| mounted(&named).is_some()) {
        say(FOREIGN);
        return false;
    }
    let Some(folder) = mounted(linux.root) else {
        say(UNMOUNTED);
        return false;
    };
    guarded(&mut call(linux, &folder), linux.root, DAY, say)
}

use xtask::bans::{self, Scope};

use crate::bans::banned;
use crate::{parsed_faults, source};

#[test]
fn a_path_that_an_attribute_names_as_text_or_as_a_value_is_held_to_the_bans() {
    let text = "#[derive(Deserialize)]
struct Held {
    #[serde(default = \"std::env::temp_dir\")]
    place: PathBuf,
    #[serde(deserialize_with = \"crate::wire::read\")]
    kept: u8,
    #[arg(default_value_t = std::thread::available_parallelism)]
    many: usize,
    #[serde(rename = \"std::fs\")]
    named: u8,
}";
    let sources = [source("crates/one/src/a.rs", text)];
    let found = banned(&sources, bans::BANS, Scope::Product);
    let mut begun: Vec<&str> = found.iter().filter_map(|fault| fault.rsplitn(2, ": ").last()).collect();
    begun.sort_unstable();
    let at = |line: usize, path: &str| format!("crates/one/src/a.rs:{line}: {path}");
    let expected = [
        at(3, "serde"),
        at(3, "std::env::temp_dir"),
        at(5, "serde"),
        at(7, "std::thread::available_parallelism"),
        at(9, "serde"),
    ];
    assert_eq!(begun, expected);
}

#[test]
fn a_function_that_only_an_attribute_names_is_in_use() {
    let lib = "crates/one/src/lib.rs";
    let text = "pub fn fallback() -> u8 { 1 }
pub fn idle() -> u8 { 2 }
pub fn parsed(text: &str) -> u8 { 3 }
#[derive(Deserialize)]
pub struct Held {
    #[serde(default = \"fallback\")]
    pub kept: u8,
    #[arg(value_parser = parsed)]
    pub read: u8,
}";
    let user = "fn made(held: &Held) -> u8 { held.kept + held.read }";
    let sources = [source(lib, text), source("crates/one/src/user.rs", user)];
    let dead = parsed_faults(&sources, xtask::names::faults);
    assert_eq!(dead, [format!("{lib}:2: idle {}", xtask::names::UNUSED)]);
}

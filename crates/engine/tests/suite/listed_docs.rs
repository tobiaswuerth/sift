use std::fs;
use std::path::Path;

use sift_engine::config::Config;
use sift_engine::settings::table::{TUNABLES, listed};

use crate::rig::Tested;

const HEAD: &str = "| Section | Key | Default | Meaning |";

#[test]
fn the_interface_docs_list_every_setting_with_its_default_and_meaning_in_the_tables_order() -> Tested {
    let docs = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/interface.md"))?;
    let rows = docs.lines().skip_while(|line| *line != HEAD).skip(2).take_while(|line| line.starts_with('|'));
    let held: Vec<&str> = rows.collect();
    let defaults = listed(&Config::default());
    let wanted: Vec<String> = TUNABLES
        .iter()
        .zip(&defaults)
        .map(|(tunable, shown)| {
            format!("| `{}` | `{}` | {} | {} |", tunable.table, tunable.key, shown.value, tunable.about)
        })
        .collect();
    assert_eq!(held, wanted);
    Ok(())
}

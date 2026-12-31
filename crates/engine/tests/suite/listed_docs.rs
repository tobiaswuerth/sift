use std::fs;
use std::path::Path;

use sift_engine::config::Config;
use sift_engine::settings::table::TUNABLES;

use crate::rig::Tested;

const HEAD: &str = "| Section | Key | Default | Meaning | Why it stays |";

#[test]
fn the_interface_docs_list_every_setting_with_its_default_meaning_and_reason_in_the_tables_order() -> Tested {
    let docs = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/interface.md"))?;
    let rows = docs.lines().skip_while(|line| *line != HEAD).skip(2).take_while(|line| line.starts_with('|'));
    let cells = rows.map(|row| row.trim_matches('|').split(" | ").map(str::trim).collect::<Vec<_>>());
    let mut held = Vec::new();
    for row in cells {
        let [table, key, default, meaning, reason] = row.as_slice() else { return Err(format!("{row:?}").into()) };
        assert!(!meaning.is_empty() && !reason.is_empty(), "{row:?}");
        held.push([(*table).to_owned(), (*key).to_owned(), (*default).to_owned()]);
    }
    let plain = Config::default();
    let wanted: Vec<[String; 3]> = TUNABLES
        .iter()
        .map(|tunable| [format!("`{}`", tunable.table), format!("`{}`", tunable.key), tunable.shown(&plain)])
        .collect();
    assert_eq!(held, wanted);
    Ok(())
}

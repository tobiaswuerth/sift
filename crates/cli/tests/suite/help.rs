use std::collections::BTreeSet;
use std::path::Path;
use std::process::Output;

use sift_testkit::golden::assert_golden;

use crate::rig::{Tested, command, refused};

const CRATE: &str = env!("CARGO_MANIFEST_DIR");
const COMMANDS: [&str; 16] = [
    "setup",
    "add",
    "remove",
    "move",
    "reader",
    "door",
    "collections",
    "sync",
    "search",
    "read",
    "status",
    "serve",
    "stop",
    "agent",
    "mcp",
    "token",
];

fn printed(output: &Output) -> String {
    let program = format!("sift{}", std::env::consts::EXE_SUFFIX);
    String::from_utf8_lossy(&output.stdout).replace(&program, "sift")
}

#[test]
fn every_command_describes_itself_with_the_text_on_record() -> Tested {
    let folder = Path::new(CRATE);
    assert_golden(folder, "help-sift.txt", &printed(&command(None, &["--help"]).output()?));
    for name in COMMANDS {
        let output = command(None, &[name, "--help"]).output()?;
        assert_golden(folder, &format!("help-{name}.txt"), &printed(&output));
    }
    Ok(())
}

#[test]
fn the_version_is_the_packages() -> Tested {
    let shown = printed(&command(None, &["--version"]).output()?);
    assert_eq!(shown, format!("sift {}\n", env!("CARGO_PKG_VERSION")));
    Ok(())
}

#[test]
fn a_command_that_does_not_exist_is_refused_with_the_exit_code_two() -> Tested {
    let (code, said) = refused(&command(None, &["frobnicate"]).output()?);
    assert_eq!(code, Some(2));
    assert!(said.contains("unrecognized subcommand 'frobnicate'"), "{said}");
    Ok(())
}

fn section_of<'a>(text: &'a str, head: &str) -> impl Iterator<Item = &'a str> {
    text.lines().skip_while(move |line| *line != head).skip(1).take_while(|line| !line.is_empty())
}

fn told_by_help(path: &[String], found: &mut BTreeSet<String>) -> Tested {
    let arguments: Vec<&str> = path.iter().map(String::as_str).chain(["--help"]).collect();
    let help = printed(&command(None, &arguments).output()?);
    let flags = section_of(&help, "Options:")
        .map(str::trim_start)
        .filter(|line| line.starts_with('-'))
        .filter_map(|line| line.split_whitespace().find(|word| word.starts_with("--")));
    for flag in flags.filter(|flag| !["--help", "--version"].contains(flag)) {
        let owner = if flag == "--home" { String::new() } else { path.join(" ") };
        found.insert(format!("{owner} {flag}").trim().to_owned());
    }
    let below: Vec<&str> = section_of(&help, "Commands:")
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .collect();
    if below.is_empty() {
        found.insert(path.join(" "));
    }
    for name in below {
        told_by_help(&path.iter().cloned().chain([name.to_owned()]).collect::<Vec<_>>(), found)?;
    }
    Ok(())
}

fn named_in(code: &str, owner: &mut String, found: &mut BTreeSet<String>) {
    let mut words = code.split_whitespace().peekable();
    if words.next_if_eq(&"sift").is_some() {
        let plain = |word: &&str| word.chars().all(|letter| letter.is_ascii_lowercase());
        *owner = std::iter::from_fn(|| words.next_if(plain)).collect::<Vec<_>>().join(" ");
        found.insert(owner.clone());
    }
    for flag in words.filter(|word| word.starts_with("--")) {
        let of = if flag == "--home" { "" } else { owner.as_str() };
        found.insert(format!("{of} {flag}").trim().to_owned());
    }
}

fn told_by_the_table(page: &str) -> BTreeSet<String> {
    let rows = page.lines().skip_while(|line| !line.starts_with("| Command or flag |")).skip(2);
    let cells = rows.take_while(|line| line.starts_with('|')).filter_map(|row| row.split('|').nth(1));
    let (mut found, mut owner) = (BTreeSet::new(), String::new());
    for code in cells.flat_map(|cell| cell.split('`').skip(1).step_by(2)) {
        named_in(code, &mut owner, &mut found);
    }
    found.remove("");
    found
}

#[test]
fn every_command_and_flag_of_the_help_stands_in_the_table_of_the_interface_and_the_table_names_no_other() -> Tested {
    let mut shown = BTreeSet::new();
    told_by_help(&[], &mut shown)?;
    shown.remove("");
    let page = std::fs::read_to_string(Path::new(CRATE).join("../../docs/interface.md"))?;
    let listed = told_by_the_table(&page);
    let unlisted: Vec<&String> = shown.difference(&listed).collect();
    let unknown: Vec<&String> = listed.difference(&shown).collect();
    assert_eq!((unlisted, unknown), (Vec::new(), Vec::new()));
    Ok(())
}

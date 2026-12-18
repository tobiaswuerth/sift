use std::collections::HashMap;

use crate::sources::Source;

pub const PACKED: &str =
    "several values packed into one parameter: give them a struct with a name, or split the function";
pub const TUPLE: &str = "a tuple under a name: make it a struct with named fields";
pub const TEXT_ERROR: &str = "an error as text: return an error type, and make its text where it is shown";
pub const TWICE: &str = "give each type and each constant a name of its own, so that a name means one thing";

const TYPES: &[&str] = &["struct ", "enum ", "trait ", "type "];

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let code: Vec<&Source> = sources.iter().filter(|source| !source.test()).collect();
    let mut found = Vec::new();
    for source in &code {
        for (number, line) in source.lines.iter().enumerate() {
            let said = [(packed(line), PACKED), (aliased(line), TUPLE), (text_error(line), TEXT_ERROR)];
            for (_, said) in said.into_iter().filter(|(holds, _)| *holds) {
                found.push(format!("{}:{}: {said}", source.path, number + 1));
            }
        }
    }
    for top in ["crates/", "xtask/"] {
        let within: Vec<&Source> = code.iter().copied().filter(|source| source.path.starts_with(top)).collect();
        found.extend(twice(&within, type_named));
        found.extend(twice(&within, constant_named));
    }
    found
}

fn packed(line: &str) -> bool {
    let bound = line.trim_start().starts_with("let ") || line.contains(" let ");
    let typed = |rest: &str| ["(", "&(", "&mut ("].iter().any(|tuple| rest.starts_with(tuple));
    !bound && !line.contains('"') && line.split("): ").skip(1).any(typed)
}

fn aliased(line: &str) -> bool {
    type_named(line).is_some() && visible(line).starts_with("type ") && line.contains("= (")
}

fn text_error(line: &str) -> bool {
    line.split("Result<").skip(1).any(|rest| rest.split('>').next().is_some_and(|inner| inner.ends_with(", String")))
}

fn visible(line: &str) -> &str {
    let rest = line.strip_prefix("pub(crate) ").or_else(|| line.strip_prefix("pub(super) "));
    rest.or_else(|| line.strip_prefix("pub ")).unwrap_or(line)
}

fn named(rest: &str) -> &str {
    rest.get(..rest.find(|letter: char| !letter.is_alphanumeric() && letter != '_').unwrap_or(rest.len()))
        .unwrap_or(rest)
}

fn type_named(line: &str) -> Option<&str> {
    let rest = visible(line);
    TYPES.iter().find_map(|kind| rest.strip_prefix(kind)).map(named)
}

fn constant_named(line: &str) -> Option<&str> {
    visible(line.trim_start()).strip_prefix("const ").filter(|rest| !rest.starts_with("fn ")).map(named)
}

fn twice(code: &[&Source], name: fn(&str) -> Option<&str>) -> Vec<String> {
    let mut first: HashMap<&str, &str> = HashMap::new();
    let mut found = Vec::new();
    for source in code {
        for (number, line) in source.lines.iter().enumerate() {
            let Some(name) = name(line).filter(|name| !name.is_empty() && *name != "_") else { continue };
            match first.get(name) {
                Some(before) => {
                    found.push(format!("{}:{}: {name} is defined in {before} too: {TWICE}", source.path, number + 1));
                }
                None => drop(first.insert(name, &source.path)),
            }
        }
    }
    found
}

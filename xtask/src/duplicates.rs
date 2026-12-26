use std::collections::{HashMap, HashSet};

use crate::sources::Source;
use crate::syntax::{Parsed, functions};

pub const WINDOW: usize = 8;
pub const LEAST_STATEMENTS: usize = 3;
pub const TWIN: &str = "the same function under other names: keep one and call it";
const DISTINCT: usize = 6;
const FUNCTION: &str = "fn ";
const LAST_COMMAS: [&str; 3] = [",)", ",]", ",}"];
const KEPT: &[&str] = &[
    "as", "break", "const", "continue", "else", "enum", "false", "fn", "for", "if", "impl", "in", "let", "loop",
    "match", "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "trait", "true", "type",
    "use", "where", "while", "Err", "None", "Ok", "Some",
];

#[must_use]
pub fn faults(sources: &[Source]) -> Vec<String> {
    let mut first: HashMap<Vec<String>, (&str, usize)> = HashMap::new();
    let mut told: HashSet<(&str, &str)> = HashSet::new();
    let mut found = Vec::new();
    for source in sources.iter().filter(|source| !source.test()) {
        let code = code(&source.lines);
        for window in code.windows(WINDOW) {
            let shape: Vec<String> = window.iter().map(|line| line.shape.clone()).collect();
            let here = window.first().map_or(0, |line| line.number);
            if shape.iter().collect::<HashSet<_>>().len() < DISTINCT {
                continue;
            }
            let (path, line) = *first.entry(shape).or_insert((source.path.as_str(), here));
            let apart = path != source.path || here.abs_diff(line) >= WINDOW;
            if apart && told.insert((path, source.path.as_str())) {
                let advice = "move the shared logic into one function";
                found.push(format!("{}:{here} repeats {path}:{line}: {advice}", source.path));
            }
        }
    }
    found
}

struct Numbered {
    number: usize,
    shape: String,
}

fn code(lines: &[String]) -> Vec<Numbered> {
    let numbered = (1_usize..).zip(lines).map(|(number, line)| (number, line.trim()));
    let kept = numbered.filter(|(_, line)| {
        line.contains(char::is_alphanumeric) && !line.starts_with("use ") && !line.starts_with("#[")
    });
    kept.map(|(number, line)| Numbered { number, shape: shaped(line) }).collect()
}

fn shaped(line: &str) -> String {
    let mut shape = String::new();
    let mut word = String::new();
    for letter in line.chars().chain([' ']) {
        if letter.is_alphanumeric() || letter == '_' {
            word.push(letter);
            continue;
        }
        if !word.is_empty() {
            let kept = KEPT.contains(&word.as_str()) || word.starts_with(char::is_numeric);
            shape.push_str(if kept { &word } else { "$" });
            word.clear();
        }
        if !letter.is_whitespace() {
            shape.push(letter);
        }
    }
    shape
}

#[must_use]
pub fn twins(parsed: &[Parsed<'_>]) -> Vec<String> {
    let mut first: HashMap<String, String> = HashMap::new();
    let mut found = Vec::new();
    for tree in parsed.iter().filter(|tree| !tree.source.test()) {
        for function in functions(tree).iter().filter(|function| !function.given) {
            let long = function.block.is_some_and(|block| block.stmts.len() >= LEAST_STATEMENTS);
            let Some(lines) = function.lines().filter(|_| long) else { continue };
            let text = tree.source.lines.get(lines).unwrap_or_default();
            let whole = text.iter().map(|line| line.trim()).collect::<Vec<_>>().join(" ");
            let signed = shaped(whole.find(FUNCTION).and_then(|at| whole.get(at..)).unwrap_or(&whole));
            let shape =
                LAST_COMMAS.iter().fold(signed, |shape, last| shape.replace(last, last.get(1..).unwrap_or_default()));
            let here = format!("{}:{} {}", function.path, function.line(), function.titled());
            match first.get(&shape) {
                Some(earlier) => found.push(format!("{here} repeats {earlier}: {TWIN}")),
                None => drop(first.insert(shape, here)),
            }
        }
    }
    found
}

use std::collections::{HashMap, HashSet};

use crate::sources::Source;

pub const WINDOW: usize = 8;
const DISTINCT: usize = 6;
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
    let numbered = lines.iter().enumerate().map(|(number, line)| (number + 1, line.trim()));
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

use crate::arguments::sorted;
use crate::drafts::Spoken;
use crate::inners::SHELLS;
use crate::outlets::{FINDING, gives_out, searched};
use crate::reserved::{HELD_PROGRAMS, named};
use crate::scripts::interprets;
use crate::standings::moves;
use crate::writers::{HERE_FOLDER, writes};

const LEAST_CAST: usize = 2;
const KEYWORDS: &[&str] = &["do", "then", "else", "elif", "elseif", "if", "while", "until", "!", "return", "="];
const PROGRAM_LEADS: &[&str] = &[
    "sudo", "command", "builtin", "env", "time", "nohup", "exec", "timeout", "nice", "ionice", "stdbuf", "setsid",
    "winpty", "xargs", "start", "busybox", "wsl",
];
const FEEDING: &str = "xargs";
const TAKING_WORDS: &[&str] = &[
    "echo",
    "printf",
    "cat",
    "grep",
    "egrep",
    "fgrep",
    "rg",
    "ls",
    "dir",
    "head",
    "tail",
    "less",
    "more",
    "wc",
    "uniq",
    "cut",
    "tr",
    "diff",
    "cmp",
    "test",
    "[",
    "[[",
    "which",
    "where",
    "whereis",
    "type",
    "man",
    "file",
    "stat",
    "jq",
    "get-content",
    "gc",
    "get-childitem",
    "gci",
    "select-string",
    "sls",
    "get-item",
    "gi",
    "test-path",
    "write-output",
    "write-host",
    "get-command",
    "gcm",
    "for",
    "foreach",
    "case",
    "function",
    "export",
    "set",
    "declare",
    "find",
];
const PATTERNED: &[&str] = &["grep", "egrep", "fgrep", "rg", "select-string", "sls"];
const LISTERS: &[&str] = &["ls", "dir", "get-childitem", "gci"];

pub struct Invoked {
    pub name: String,
    pub at: usize,
    pub feeding: bool,
}

fn assigned(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_')
    })
}

fn leads(words: &[String]) -> usize {
    let mut pairs = words.iter().zip(words.iter().skip(1).map(String::as_str).chain([""]));
    let lead = |(word, next): &(&String, &str)| {
        let cast = word.starts_with('[') && word.ends_with(']') && word.len() > LEAST_CAST;
        let taken = word.starts_with('$') && *next == "=";
        cast || taken || assigned(word) || KEYWORDS.contains(&word.to_lowercase().as_str())
    };
    pairs.by_ref().take_while(lead).count()
}

fn known(word: &str) -> bool {
    let name = named(word);
    let name = name.as_str();
    [PROGRAM_LEADS, TAKING_WORDS, HELD_PROGRAMS, SHELLS].iter().any(|programs| programs.contains(&name))
        || moves(name)
        || writes(name)
        || gives_out(name)
        || interprets(name)
}

#[must_use]
pub fn called(words: &[String]) -> Option<Invoked> {
    let (mut at, mut feeding) = (0_usize, false);
    loop {
        at = at.saturating_add(leads(words.get(at..)?));
        let word = words.get(at)?;
        let name = named(word);
        let rest = words.get(at.saturating_add(1)..).unwrap_or_default();
        let next = if PROGRAM_LEADS.contains(&name.as_str()) {
            feeding |= name == FEEDING;
            let plain = |later: &String| later.starts_with(char::is_alphabetic) && !assigned(later);
            Some(rest.iter().position(|later| known(later)).or_else(|| rest.iter().position(plain))?)
        } else {
            rest.iter().position(|later| HELD_PROGRAMS.contains(&named(later).as_str())).filter(|_| !known(word))
        };
        let Some(next) = next else { return Some(Invoked { name, at, feeding }) };
        at = at.saturating_add(next).saturating_add(1);
    }
}

#[must_use]
pub fn listed(spoken: &Spoken) -> Vec<String> {
    let Some((first, rest)) = spoken.words.split_first() else { return Vec::new() };
    let name = named(first);
    if name == FINDING {
        return searched(rest);
    }
    let plain = sorted(&name, rest, &[]).plain;
    if LISTERS.contains(&name.as_str()) && plain.is_empty() {
        return vec![HERE_FOLDER.to_owned()];
    }
    let pattern = usize::from(PATTERNED.contains(&name.as_str()));
    let said = (!TAKING_WORDS.contains(&name.as_str())).then(|| first.clone());
    said.into_iter().chain(plain.into_iter().skip(pattern)).collect()
}

#[must_use]
pub fn handed_text(spoken: &Spoken) -> Vec<String> {
    let said = match spoken.words.split_first() {
        Some((first, [])) => first.clone(),
        Some((_, rest)) => rest.join(" "),
        None => String::new(),
    };
    spoken.bodies.iter().cloned().chain([said]).collect()
}

use crate::drafts::Spoken;
use crate::inners::SHELLS;
use crate::reserved::{HELD_PROGRAMS, named};
use crate::scripts::interprets;

const LEAST_CAST: usize = 2;
const KEYWORDS: &[&str] =
    &["do", "then", "else", "elif", "elseif", "if", "while", "until", "!", "return", "=", "+=", "-=", "try", "finally"];
const ASSIGNING: &[&str] = &["=", "+=", "-="];
const COMPOUND: &[char] = &['+', '-', '*', '/', '%', '?'];
const PROGRAM_PATHS: &[&str] = &["./", "../", "/", "~/", ".\\", "..\\"];
const PROGRAM_LEADS: &[&str] = &[
    "sudo", "command", "builtin", "env", "time", "nohup", "exec", "timeout", "nice", "ionice", "stdbuf", "setsid",
    "winpty", "xargs", "start", "busybox", "wsl",
];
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
    "resolve-path",
    "rvpa",
    "convert-path",
    "cvpa",
    "fd",
    "fdfind",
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
const HANDLING_FILES: &[&str] = &[
    "cd",
    "chdir",
    "set-location",
    "sl",
    "pushd",
    "push-location",
    "popd",
    "pop-location",
    "rm",
    "ri",
    "remove-item",
    "rmdir",
    "rd",
    "del",
    "erase",
    "unlink",
    "shred",
    "gzip",
    "gunzip",
    "mkdir",
    "md",
    "ni",
    "new-item",
    "tee",
    "sponge",
    "clear-item",
    "cli",
    "touch",
    "truncate",
    "rustfmt",
    "set-content",
    "sc",
    "add-content",
    "ac",
    "out-file",
    "clear-content",
    "clc",
    "tee-object",
    "set-item",
    "si",
    "export-csv",
    "epcsv",
    "export-clixml",
    "zip",
    "patch",
    "cp",
    "copy",
    "cpi",
    "copy-item",
    "rsync",
    "scp",
    "install",
    "xcopy",
    "robocopy",
    "mv",
    "move",
    "mi",
    "move-item",
    "ren",
    "rni",
    "rename-item",
    "ln",
    "mklink",
    "chmod",
    "chown",
    "chgrp",
    "expand-archive",
    "compress-archive",
    "curl",
    "wget",
    "iwr",
    "invoke-webrequest",
    "irm",
    "invoke-restmethod",
    "sort",
    "start-process",
    "saps",
    "sed",
    "tar",
    "unzip",
    "dd",
];

pub struct Invoked {
    pub name: String,
    pub at: usize,
}

fn uncast(word: &str) -> &str {
    let mut rest = word;
    while let Some((_, after)) = rest.strip_prefix('[').and_then(|cast| cast.split_once(']')) {
        rest = after;
    }
    rest
}

fn variable(word: &str) -> bool {
    uncast(word).starts_with('$')
}

fn assigned(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        let name = uncast(name).trim_end_matches(COMPOUND);
        let name = name.strip_prefix('$').unwrap_or(name);
        !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_' || letter == ':')
    })
}

#[must_use]
pub fn parted(words: &[String]) -> Vec<String> {
    let glued = words
        .first()
        .and_then(|first| first.split_once('='))
        .filter(|(name, run)| variable(name) && assigned(&format!("{name}=")) && !run.is_empty());
    let Some((name, run)) = glued else { return words.to_vec() };
    let later = words.iter().skip(1).cloned();
    [name.trim_end_matches(COMPOUND), "=", run].map(str::to_owned).into_iter().chain(later).collect()
}

fn leads(words: &[String]) -> usize {
    let mut pairs = words.iter().zip(words.iter().skip(1).map(String::as_str).chain([""]));
    let lead = |(word, next): &(&String, &str)| {
        let cast = word.starts_with('[') && uncast(word).is_empty() && word.len() > LEAST_CAST;
        let taken = variable(word) && ASSIGNING.contains(next);
        cast || taken || assigned(word) || KEYWORDS.contains(&word.to_lowercase().as_str())
    };
    pairs.by_ref().take_while(lead).count()
}

fn pathed(word: &str) -> bool {
    PROGRAM_PATHS.iter().any(|lead| word.starts_with(lead)) || word.chars().nth(1) == Some(':')
}

fn program_after(rest: &[String]) -> Option<usize> {
    let before = |at: usize| at.checked_sub(1).and_then(|before| rest.get(before));
    let run = |(at, word): (usize, &String)| {
        let bare = !word.contains(['/', '\\']) && known(word);
        let valued = before(at).is_some_and(|option| option.starts_with('-'));
        bare || (pathed(word) && (known(word) || !valued))
    };
    let plain = |later: &String| later.starts_with(char::is_alphabetic) && !assigned(later);
    rest.iter().enumerate().position(run).or_else(|| rest.iter().position(plain))
}

fn known(word: &str) -> bool {
    let name = named(word);
    let name = name.as_str();
    let programs = [PROGRAM_LEADS, TAKING_WORDS, HANDLING_FILES, HELD_PROGRAMS, SHELLS];
    programs.iter().any(|programs| programs.contains(&name)) || interprets(name)
}

#[must_use]
pub fn called(words: &[String]) -> Option<Invoked> {
    let mut at = 0_usize;
    loop {
        at = at.saturating_add(leads(words.get(at..)?));
        let word = words.get(at)?;
        let name = named(word);
        let rest = words.get(at.saturating_add(1)..).unwrap_or_default();
        let next = if PROGRAM_LEADS.contains(&name.as_str()) {
            Some(program_after(rest)?)
        } else {
            rest.iter().position(|later| HELD_PROGRAMS.contains(&named(later).as_str())).filter(|_| !known(word))
        };
        let Some(next) = next else { return Some(Invoked { name, at }) };
        at = at.saturating_add(next).saturating_add(1);
    }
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

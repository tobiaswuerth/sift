use crate::arguments::sorted;
use crate::drafts::Spoken;
use crate::inners::SHELLS;
use crate::outlets::{FINDING, gives_out, searched};
use crate::reserved::{HELD_PROGRAMS, named};
use crate::scripts::interprets;
use crate::standings::moves;
use crate::writers::{HERE_FOLDER, writes};

const LEAST_CAST: usize = 2;
const KEYWORDS: &[&str] =
    &["do", "then", "else", "elif", "elseif", "if", "while", "until", "!", "return", "=", "+=", "-=", "try", "finally"];
const ASSIGNING: &[&str] = &["=", "+=", "-="];
const COMPOUND: &[char] = &['+', '-', '*', '/', '%', '?'];
const PROGRAM_PATHS: &[&str] = &["./", "../", "/", "~/", ".\\", "..\\"];
const MOVING_OPTIONS: &[&str] = &["--cd", "--chdir", "-C", "-D"];
const FED_MARK: &str = "{}";
const MARKING: &[&str] = &["-I", "-i", "--replace"];
const GIT_NAME: &str = "git";
const GIT_SEARCH: &str = "grep";
const GIT_LIST: &str = "ls-files";
const OPTIONS_END: &str = "--";
const PATTERN_SIGNS: &[char] = &['*', '?', '['];
const STDIN_SEARCHERS: &[&str] = &["grep", "egrep", "fgrep", "rg", "select-string", "sls"];
const PATTERN_OPTIONS: &[&str] = &["-e", "--regexp", "-f", "--file"];
const RECURSIVE_WORDS: &[&str] = &["--recursive", "--dereference-recursive"];
const SEARCH_VALUED: &[&str] = &[
    "--after-context",
    "--before-context",
    "--context",
    "--exclude",
    "--exclude-dir",
    "--extension",
    "--file",
    "--glob",
    "--iglob",
    "--include",
    "--max-count",
    "--max-depth",
    "--regexp",
    "--threads",
    "--type",
    "--type-not",
    "-A",
    "-B",
    "-C",
    "-T",
    "-d",
    "-e",
    "-f",
    "-g",
    "-j",
    "-m",
    "-t",
];
const GIT_SWITCHES: &[&str] = &[
    "--cached",
    "--exclude-standard",
    "--extended-regexp",
    "--files-with-matches",
    "--fixed-strings",
    "--ignore-case",
    "--modified",
    "--name-only",
    "--others",
    "--perl-regexp",
    "--untracked",
    "--word-regexp",
    "-E",
    "-F",
    "-I",
    "-P",
    "-c",
    "-i",
    "-l",
    "-n",
    "-o",
    "-w",
    "-z",
];
const PATH_JOINING: &str = "join-path";
const NAMING: &[&str] = &[
    "ls",
    "dir",
    "get-childitem",
    "gci",
    "git",
    "cat",
    "get-content",
    "gc",
    "get-item",
    "gi",
    "join-path",
    "resolve-path",
    "rvpa",
    "convert-path",
    "cvpa",
];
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
const PATTERNED: &[&str] = &["grep", "egrep", "fgrep", "rg", "fd", "fdfind", "select-string", "sls"];
const LISTERS: &[&str] = &["ls", "dir", "get-childitem", "gci"];

pub struct Invoked {
    pub name: String,
    pub at: usize,
    pub feeding: bool,
    pub moved: bool,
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
    [PROGRAM_LEADS, TAKING_WORDS, HELD_PROGRAMS, SHELLS].iter().any(|programs| programs.contains(&name))
        || moves(name)
        || writes(name)
        || gives_out(name)
        || interprets(name)
}

#[must_use]
pub fn called(words: &[String]) -> Option<Invoked> {
    let (mut at, mut feeding, mut moved) = (0_usize, false, false);
    loop {
        at = at.saturating_add(leads(words.get(at..)?));
        let word = words.get(at)?;
        let name = named(word);
        let rest = words.get(at.saturating_add(1)..).unwrap_or_default();
        let next = if PROGRAM_LEADS.contains(&name.as_str()) {
            feeding |= name == FEEDING;
            let next = program_after(rest)?;
            moved |= rest.iter().take(next).any(|option| MOVING_OPTIONS.contains(&optioned(option)));
            Some(next)
        } else {
            rest.iter().position(|later| HELD_PROGRAMS.contains(&named(later).as_str())).filter(|_| !known(word))
        };
        let Some(next) = next else { return Some(Invoked { name, at, feeding, moved }) };
        at = at.saturating_add(next).saturating_add(1);
    }
}

fn optioned(word: &str) -> &str {
    word.split_once('=').map_or(word, |(option, _)| option)
}

#[must_use]
pub fn fed_mark(leading: &[String]) -> String {
    let mut words = leading.iter().skip_while(|word| named(word) != FEEDING);
    let mut mark = None;
    while let Some(word) = words.next() {
        let joined =
            MARKING.iter().find_map(|option| word.strip_prefix(option)).map(|rest| rest.trim_start_matches('='));
        mark = match joined {
            Some("") if word == "-I" => words.next().cloned(),
            Some("") => Some(FED_MARK.to_owned()),
            Some(named) => Some(named.to_owned()),
            None => mark,
        };
    }
    mark.unwrap_or_else(|| FED_MARK.to_owned())
}

#[must_use]
pub fn naming(spoken: &Spoken) -> Vec<String> {
    let name = spoken.words.first().map_or_default(|first| named(first));
    let names = name == FINDING || NAMING.contains(&name.as_str()) || PATTERNED.contains(&name.as_str());
    if names { listed(spoken) } else { Vec::new() }
}

fn tracked(rest: &[String]) -> Vec<String> {
    let here = vec![HERE_FOLDER.to_owned()];
    let Some((verb, later)) = rest.split_first() else { return here };
    let plain: Vec<String> = later.iter().filter(|word| !word.starts_with('-')).cloned().collect();
    let switches = later.iter().filter(|word| word.starts_with('-') && word.as_str() != OPTIONS_END);
    let known = switches.map(String::as_str).all(|switch| GIT_SWITCHES.contains(&switch));
    let paths = match verb.as_str() {
        GIT_SEARCH => plain.into_iter().skip(1).collect(),
        GIT_LIST => plain,
        _ => Vec::new(),
    };
    let wide = |path: &String| path.starts_with(':') || (path.contains(PATTERN_SIGNS) && !path.contains('/'));
    if known && !paths.is_empty() && !paths.iter().any(wide) { paths } else { here }
}

fn recursive(word: &str) -> bool {
    let cluster = word.starts_with('-') && !word.starts_with("--");
    RECURSIVE_WORDS.contains(&word) || (cluster && word.contains(['r', 'R']))
}

fn plain_words(name: &str, rest: &[String]) -> Vec<String> {
    let searching = PATTERNED.contains(&name);
    let patterned = searching && !rest.iter().any(|word| PATTERN_OPTIONS.contains(&word.as_str()));
    let aside = if searching { SEARCH_VALUED } else { &[] };
    sorted(name, rest, aside).plain.into_iter().skip(usize::from(patterned)).collect()
}

fn filters(name: &str, spoken: &Spoken, rest: &[String]) -> bool {
    STDIN_SEARCHERS.contains(&name) && spoken.source.is_some() && !rest.iter().any(|word| recursive(word))
}

#[must_use]
pub fn listed(spoken: &Spoken) -> Vec<String> {
    let Some((first, rest)) = spoken.words.split_first() else { return Vec::new() };
    let name = named(first);
    if name == FINDING {
        return searched(rest);
    }
    if name == GIT_NAME {
        return tracked(rest);
    }
    let plain = plain_words(&name, rest);
    if name == PATH_JOINING {
        return vec![plain.join("/")];
    }
    if (PATTERNED.contains(&name.as_str()) || LISTERS.contains(&name.as_str())) && plain.is_empty() {
        return if filters(&name, spoken, rest) { Vec::new() } else { vec![HERE_FOLDER.to_owned()] };
    }
    let said = (!TAKING_WORDS.contains(&name.as_str())).then(|| first.clone());
    said.into_iter().chain(plain).collect()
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

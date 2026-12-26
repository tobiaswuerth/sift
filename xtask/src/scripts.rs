use std::ops::Range;

use crate::reserved::{HELD_PROGRAMS, named, reserved, unvalued};

struct Speaker {
    names: &'static [&'static str],
    scripted: &'static [char],
    valued: &'static [&'static str],
    remarks: &'static [&'static str],
    ticks: bool,
}

const AWKS: &[&str] = &["awk", "gawk"];
const AWK_ASIDE: &[&str] = &["-F", "-v", "-f", "--file", "-i", "--include"];
const SPEAKERS: &[Speaker] = &[
    Speaker {
        names: &["python", "python3", "py"],
        scripted: &['c'],
        valued: &["-X", "-W", "-Q"],
        remarks: &["#"],
        ticks: false,
    },
    Speaker {
        names: &["node", "deno", "bun"],
        scripted: &['e', 'p'],
        valued: &["-r", "--require", "--import", "--loader"],
        remarks: &["//"],
        ticks: false,
    },
    Speaker { names: &["ruby"], scripted: &['e'], valued: &["-r", "-I", "-C"], remarks: &["#"], ticks: true },
    Speaker { names: &["perl"], scripted: &['e', 'E'], valued: &["-I", "-M"], remarks: &["#"], ticks: true },
    Speaker { names: &["php"], scripted: &['r'], valued: &["-d", "-c", "-z"], remarks: &["#", "//"], ticks: true },
    Speaker { names: &["lua"], scripted: &['e'], valued: &["-l"], remarks: &["--"], ticks: false },
    Speaker { names: AWKS, scripted: &[], valued: AWK_ASIDE, remarks: &["#"], ticks: false },
];
const VERSIONED: &str = "python3.";
const FIRST_SPEAKER: &str = "python";
const SCRIPT_WORDS: &[&str] = &["--eval", "--print", "eval"];
const MODULE: &str = "-m";
const LONGEST_CLUSTER: usize = 4;
pub const FROM_INPUT: &str = "-";
const QUOTE_MARKS: &[char] = &['"', '\'', '`'];
const BACKTICK: char = '`';
const WORD_ENDS: &[char] =
    &['"', '\'', '`', ' ', '\t', '\n', '\r', ';', ',', '(', ')', '[', ']', '{', '}', '=', '+', '>', '<'];
const LIST_OPEN: &[char] = &['[', '('];
const RUNNING_SIGNS: &[&str] = &["system", "popen", "subprocess", "spawn", "exec", "run(", "qx"];
pub struct Scripted {
    pub commands: Vec<Vec<String>>,
    pub reserved: Option<String>,
}

struct Strung<'script> {
    text: &'script str,
    at: Range<usize>,
    mark: char,
}

fn speaker(name: &str) -> Option<&'static Speaker> {
    let name = if name.starts_with(VERSIONED) { FIRST_SPEAKER } else { name };
    SPEAKERS.iter().find(|speaker| speaker.names.contains(&name))
}

#[must_use]
pub fn interprets(name: &str) -> bool {
    speaker(name).is_some()
}

impl Speaker {
    fn follows(&self, word: &str) -> bool {
        let cluster = word.starts_with('-') && !word.starts_with("--") && word.len() <= LONGEST_CLUSTER;
        SCRIPT_WORDS.contains(&word) || (cluster && word.ends_with(self.scripted))
    }

    fn joins(&self, word: &str) -> bool {
        let short = word.strip_prefix('-').filter(|rest| !rest.starts_with('-') && rest.len() > 1);
        short.is_some_and(|rest| rest.starts_with(self.scripted))
    }
}

#[must_use]
pub fn scripts(name: &str, arguments: &[String], handed: &[String]) -> Vec<String> {
    let Some(speaker) = speaker(name) else { return Vec::new() };
    if AWKS.contains(&name) {
        return unvalued(arguments, AWK_ASIDE).into_iter().take(1).cloned().collect();
    }
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        if speaker.valued.contains(&word.as_str()) {
            let _value = words.next();
        } else if speaker.follows(word) {
            return words.next().cloned().into_iter().collect();
        } else if speaker.joins(word) {
            return vec![word.clone()];
        } else if word == MODULE || !word.starts_with('-') {
            return Vec::new();
        } else if word == FROM_INPUT {
            break;
        }
    }
    handed.to_vec()
}

fn said(script: &str) -> Vec<String> {
    script.split(WORD_ENDS).filter(|word| !word.is_empty()).map(str::to_owned).collect()
}

fn closing(tail: &str, mark: &str) -> Option<usize> {
    let spans = mark.len() > 1 || mark.starts_with(BACKTICK);
    let mut escaped = false;
    for (at, letter) in tail.char_indices() {
        if !escaped && tail.get(at..).is_some_and(|rest| rest.starts_with(mark)) {
            return Some(at);
        }
        if letter == '\n' && !spans {
            return None;
        }
        escaped = letter == '\\' && !escaped;
    }
    None
}

fn remarked(script: &str, at: usize, remarks: &[&str]) -> bool {
    let fresh = script.get(..at).is_none_or(|before| before.is_empty() || before.ends_with(char::is_whitespace));
    fresh && script.get(at..).is_some_and(|tail| remarks.iter().any(|lead| tail.starts_with(lead)))
}

fn literals<'script>(script: &'script str, remarks: &[&str]) -> Option<Vec<Strung<'script>>> {
    let mut found = Vec::new();
    let mut at = 0_usize;
    while let Some(tail) = script.get(at..).filter(|tail| !tail.is_empty()) {
        let letter = tail.chars().next().unwrap_or_default();
        if remarked(script, at, remarks) {
            at = at.saturating_add(tail.find('\n').unwrap_or(tail.len()).max(1));
        } else if QUOTE_MARKS.contains(&letter) {
            let triple = letter.to_string().repeat(3);
            let mark = if tail.starts_with(&triple) { triple.as_str() } else { tail.get(..1)? };
            let start = at.saturating_add(mark.len());
            let end = start.saturating_add(closing(script.get(start..)?, mark)?);
            found.push(Strung { text: script.get(start..end)?, at: start..end, mark: letter });
            at = end.saturating_add(mark.len());
        } else {
            at = at.saturating_add(letter.len_utf8().max(1));
        }
    }
    Some(found)
}

fn inside(quoted: &[Strung<'_>], at: usize) -> bool {
    quoted.iter().any(|one| one.at.contains(&at))
}

fn bracketed(script: &str, open: usize, quoted: &[Strung<'_>]) -> Range<usize> {
    let mut depth = 0_usize;
    for (offset, letter) in script.get(open..).unwrap_or_default().char_indices() {
        let at = open.saturating_add(offset);
        if inside(quoted, at) {
            continue;
        }
        match letter {
            '(' | '[' | '{' => depth = depth.saturating_add(1),
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 {
            return open..at;
        }
    }
    open..script.len()
}

fn signs<'text>(lowered: &'text str, sign: &'text str, quoted: &[Strung<'_>]) -> Vec<usize> {
    lowered.match_indices(sign).map(|(at, _)| at).filter(|at| !inside(quoted, *at)).collect()
}

fn started(lowered: &str, script: &str, at: usize, quoted: &[Strung<'_>]) -> Option<Vec<String>> {
    let line = lowered.get(at..)?.find('\n').map_or(lowered.len(), |end| at.saturating_add(end));
    let open = lowered.get(at..line)?.find('(').map(|open| at.saturating_add(open));
    let within = open.map_or(at..line, |open| bracketed(script, open, quoted));
    let said: Vec<&str> = quoted.iter().filter(|one| within.contains(&one.at.start)).map(|one| one.text).collect();
    let inner = open.and_then(|open| script.get(open.saturating_add(1)..within.end)).unwrap_or_default();
    let listed = inner.trim_start().starts_with(LIST_OPEN);
    let words = if listed { said.iter().map(|word| (*word).to_owned()).collect() } else { vec![said.join(" ")] };
    (!said.is_empty()).then_some(words)
}

fn commands(lowered: &str, script: &str, speaker: Option<&Speaker>, quoted: &[Strung<'_>]) -> Vec<Vec<String>> {
    let ticks = speaker.is_some_and(|speaker| speaker.ticks);
    let ticked = quoted.iter().filter(|one| ticks && one.mark == BACKTICK).map(|one| vec![one.text.to_owned()]);
    let run = RUNNING_SIGNS.iter().flat_map(|sign| signs(lowered, sign, quoted));
    ticked.chain(run.filter_map(|at| started(lowered, script, at, quoted))).collect()
}

fn held_call(texts: &[&str]) -> Option<String> {
    texts.iter().enumerate().find_map(|(at, word)| {
        let name = named(word);
        let rest: Vec<String> = texts.iter().skip(at.saturating_add(1)).map(|later| (*later).to_owned()).collect();
        HELD_PROGRAMS.contains(&name.as_str()).then(|| reserved(&name, &rest)).flatten()
    })
}

fn unreadable(lowered: &str, script: &str) -> Scripted {
    let words = said(script);
    let texts: Vec<&str> = words.iter().map(String::as_str).collect();
    let runs = RUNNING_SIGNS.iter().any(|sign| lowered.contains(sign)) || script.contains(BACKTICK);
    Scripted { commands: Vec::new(), reserved: held_call(&texts).filter(|_| runs) }
}

#[must_use]
pub fn read_script(name: &str, script: &str) -> Scripted {
    let lowered = script.to_ascii_lowercase();
    let speaker = speaker(name);
    let Some(quoted) = literals(script, speaker.map_or(&[], |speaker| speaker.remarks)) else {
        return unreadable(&lowered, script);
    };
    let commands = commands(&lowered, script, speaker, &quoted);
    let texts: Vec<&str> = quoted.iter().map(|one| one.text).collect();
    let runs = RUNNING_SIGNS.iter().any(|sign| !signs(&lowered, sign, &quoted).is_empty());
    Scripted { reserved: held_call(&texts).filter(|_| runs || !commands.is_empty()), commands }
}

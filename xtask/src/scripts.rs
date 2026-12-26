use std::ops::Range;

use crate::arguments::sorted;
use crate::reserved::{HELD_PROGRAMS, named, reserved};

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
const PATTERN_MARKS: &[char] = &['*', '?'];
const WALKING_SIGNS: &[&str] = &["glob(", "walk("];
const HERE_NAMES: &[&str] = &[".", "./"];
const HERE_PREFIX: &str = "./";
const HERE_CALLS: &[&str] = &["path()", "cwd()"];
const MODULES: &[&str] = &["glob.", "os.", "fs.", "dir."];
const RECEIVING: &str = "). ";
const LIST_OPEN: &[char] = &['[', '('];
const OUTPUT_CALLS: &[&str] = &["stdout.write", "stderr.write"];
const WRITING_SIGNS: &[&str] = &[
    "write",
    "unlink",
    "remove",
    "rmtree",
    "rmdir",
    "rename",
    "truncate",
    "mkdir",
    "makedirs",
    "touch",
    "copy",
    "move(",
    "delete",
    "appendfile",
    "rmsync",
    "symlink",
    "chmod",
    "os.replace",
];
const RENAMING: &str = ".replace(";
pub const OPENING_CALL: &str = "open";
const WRITING_MODES: &[char] = &['w', 'a', 'x', '+'];
const MODE_LETTERS: &str = "rwaxbt+";
const MODE_LEADS: &[&str] = &[",", "mode=", "("];
const READING_CALLS: &[&str] = &["open(", "readfilesync(", "readfile(", "read_text(", "fopen("];
const READ_AFTER: &str = ").read";
const RUNNING_SIGNS: &[&str] = &["system", "popen", "subprocess", "spawn", "exec", "run(", "qx"];
pub struct Scripted {
    pub places: Vec<String>,
    pub commands: Vec<Vec<String>>,
    pub reserved: Option<String>,
    pub walked: bool,
}

struct Strung<'script> {
    text: &'script str,
    at: Range<usize>,
    mark: char,
}

struct Bracketed {
    within: Range<usize>,
    listed: bool,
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
        return sorted(name, arguments, AWK_ASIDE).plain.into_iter().take(1).collect();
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

fn writing_mode(call: &str) -> bool {
    let pieces: Vec<&str> = call.split(QUOTE_MARKS).collect();
    let mode = |piece: &str| piece.contains(WRITING_MODES) && piece.chars().all(|letter| MODE_LETTERS.contains(letter));
    pieces.windows(2).any(|pair| {
        matches!(pair, [before, piece] if mode(piece) && MODE_LEADS.iter().any(|lead| before.trim_end().ends_with(lead)))
    })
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

fn named_in(text: &str) -> Vec<String> {
    let named = said(text).into_iter().filter_map(|word| match word.find(PATTERN_MARKS) {
        None => Some(word),
        Some(at) => word.get(..at).and_then(|start| start.rsplit_once('/')).map(|(folder, _)| folder.to_owned()),
    });
    named.collect()
}

fn only_read(lowered: &str, quoted: &Strung<'_>) -> bool {
    let before = lowered.get(..quoted.at.start.saturating_sub(1)).unwrap_or_default().trim_end();
    let after = lowered.get(quoted.at.end.saturating_add(1)..).unwrap_or_default();
    let call = after.split(')').next().unwrap_or_default();
    let opened = READING_CALLS.iter().any(|reader| before.ends_with(reader)) && !writing_mode(call);
    opened || after.trim_start().starts_with(READ_AFTER)
}

fn inside(quoted: &[Strung<'_>], at: usize) -> bool {
    quoted.iter().any(|one| one.at.contains(&at))
}

fn bracketed(script: &str, open: usize, quoted: &[Strung<'_>]) -> Bracketed {
    let (mut depth, mut listed) = (0_usize, false);
    for (offset, letter) in script.get(open..).unwrap_or_default().char_indices() {
        let at = open.saturating_add(offset);
        if inside(quoted, at) {
            continue;
        }
        match letter {
            '(' | '[' | '{' => depth = depth.saturating_add(1),
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            ',' if depth == 1 => listed = true,
            _ => {}
        }
        if depth == 0 {
            return Bracketed { within: open..at, listed };
        }
    }
    Bracketed { within: open..script.len(), listed }
}

fn signs<'text>(lowered: &'text str, sign: &'text str, quoted: &[Strung<'_>]) -> Vec<usize> {
    lowered.match_indices(sign).map(|(at, _)| at).filter(|at| !inside(quoted, *at)).collect()
}

fn renames(lowered: &str, script: &str, quoted: &[Strung<'_>]) -> bool {
    let opens =
        signs(lowered, RENAMING, quoted).into_iter().map(|at| at.saturating_add(RENAMING.len()).saturating_sub(1));
    opens.into_iter().any(|open| !bracketed(script, open, quoted).listed)
}

fn started(lowered: &str, script: &str, at: usize, quoted: &[Strung<'_>]) -> Option<Vec<String>> {
    let line = lowered.get(at..)?.find('\n').map_or(lowered.len(), |end| at.saturating_add(end));
    let open = lowered.get(at..line)?.find('(').map(|open| at.saturating_add(open));
    let within = open.map_or(at..line, |open| bracketed(script, open, quoted).within);
    let said: Vec<&str> = quoted.iter().filter(|one| within.contains(&one.at.start)).map(|one| one.text).collect();
    let inner = open.and_then(|open| script.get(open.saturating_add(1)..within.end)).unwrap_or_default();
    let listed = inner.trim_start().starts_with(LIST_OPEN);
    let words = if listed { said.iter().map(|word| (*word).to_owned()).collect() } else { vec![said.join(" ")] };
    (!said.is_empty()).then_some(words)
}

fn receiver(lowered: &str, at: usize) -> &str {
    let before = lowered.get(..at).unwrap_or_default();
    before.trim_end_matches(|letter: char| letter.is_alphanumeric() || letter == '_')
}

fn folder_before<'script>(receiver: &str, quoted: &[Strung<'script>]) -> Option<&'script str> {
    let before = quoted.iter().rev().find(|one| one.at.end < receiver.len())?;
    let between = receiver.get(before.at.end.saturating_add(1)..)?;
    between.chars().all(|letter| RECEIVING.contains(letter)).then_some(before.text)
}

fn stands_here(lowered: &str, quoted: &[Strung<'_>]) -> bool {
    quoted.iter().any(|one| HERE_NAMES.contains(&one.text)) || HERE_CALLS.iter().any(|call| lowered.contains(call))
}

fn walked_here(lowered: &str, script: &str, at: usize, quoted: &[Strung<'_>]) -> bool {
    let open = lowered.get(at..).and_then(|rest| rest.find('(')).map_or(at, |open| at.saturating_add(open));
    let within = bracketed(script, open, quoted).within;
    let Some(first) = quoted.iter().find(|one| within.contains(&one.at.start)) else { return false };
    let asked = first.text.trim_start_matches(HERE_PREFIX);
    let receiver = receiver(lowered, at);
    let own = receiver.ends_with('.') && !MODULES.iter().any(|module| receiver.ends_with(module));
    let from_here = folder_before(receiver, quoted)
        .map_or_else(|| !own || stands_here(lowered, quoted), |folder| HERE_NAMES.contains(&folder));
    (HERE_NAMES.contains(&asked) || asked.is_empty() || asked.starts_with(PATTERN_MARKS)) && from_here
}

fn walks_here(lowered: &str, script: &str, quoted: &[Strung<'_>]) -> bool {
    let found =
        |sign: &&str| signs(lowered, sign, quoted).into_iter().any(|at| walked_here(lowered, script, at, quoted));
    WALKING_SIGNS.iter().any(found)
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

fn writes(name: &str, lowered: &str) -> bool {
    (AWKS.contains(&name) && lowered.contains('>'))
        || WRITING_SIGNS.iter().any(|sign| lowered.contains(sign))
        || (lowered.contains(OPENING_CALL) && writing_mode(lowered))
}

fn unreadable(name: &str, lowered: &str, script: &str) -> Scripted {
    let words = said(script);
    let texts: Vec<&str> = words.iter().map(String::as_str).collect();
    let runs = RUNNING_SIGNS.iter().any(|sign| lowered.contains(sign)) || script.contains(BACKTICK);
    let reserved = held_call(&texts).filter(|_| runs);
    let writes = writes(name, lowered) || lowered.contains(RENAMING);
    let places = if writes { words.iter().flat_map(|word| named_in(word)).collect() } else { Vec::new() };
    Scripted { places, commands: Vec::new(), reserved, walked: false }
}

#[must_use]
pub fn read_script(name: &str, script: &str) -> Scripted {
    let blank = |text: String, call: &&str| text.replace(*call, &" ".repeat(call.len()));
    let lowered = OUTPUT_CALLS.iter().fold(script.to_ascii_lowercase(), blank);
    let speaker = speaker(name);
    let Some(quoted) = literals(script, speaker.map_or(&[], |speaker| speaker.remarks)) else {
        return unreadable(name, &lowered, script);
    };
    let writes = writes(name, &lowered) || renames(&lowered, script, &quoted);
    let named = quoted.iter().filter(|one| writes && !only_read(&lowered, one));
    let commands = commands(&lowered, script, speaker, &quoted);
    let texts: Vec<&str> = quoted.iter().map(|one| one.text).collect();
    let runs = RUNNING_SIGNS.iter().any(|sign| !signs(&lowered, sign, &quoted).is_empty());
    Scripted {
        places: named.flat_map(|one| named_in(one.text)).collect(),
        reserved: held_call(&texts).filter(|_| runs || !commands.is_empty()),
        commands,
        walked: writes && walks_here(&lowered, script, &quoted),
    }
}

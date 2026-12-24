use crate::grounds::{Grounds, absolute, placed};

const LEADS: &[&str] =
    &["do", "then", "else", "elif", "if", "while", "until", "!", "sudo", "command", "env", "time", "nohup", "exec"];
const SHELLS: &[&str] = &["sh", "bash", "zsh", "cmd", "powershell", "pwsh"];
const SCRIPT_OPTIONS: &[&str] = &["-c", "-lc", "-command", "/c"];
const MOVES: &[&str] = &["cd", "chdir", "pushd", "popd", "set-location", "sl"];
const COPIERS: &[&str] = &["cp", "copy", "cpi", "copy-item"];
const FILLERS: &[&str] = &["set-content", "sc", "add-content", "ac", "out-file", "clear-content", "clc", "tee-object"];
const CHANGERS: &[&str] = &[
    "mv",
    "move",
    "mi",
    "move-item",
    "rm",
    "ri",
    "remove-item",
    "rmdir",
    "rd",
    "del",
    "erase",
    "mkdir",
    "md",
    "ni",
    "new-item",
    "ren",
    "rni",
    "rename-item",
    "tee",
    "touch",
];
const PROMPT_COMMANDS: &[&str] = &["copy", "move", "rmdir", "rd", "del", "erase", "mkdir", "md"];
const ASIDE: &[&str] = &[
    "-itemtype",
    "-type",
    "-value",
    "-inputobject",
    "-encoding",
    "-filter",
    "-include",
    "-exclude",
    "-name",
    "-newname",
    "-erroraction",
    "-m",
    "--mode",
];
const DESTINATIONS: &[&str] = &["-destination", "-t", "--target-directory"];
const DESTINATION_SET: &str = "--target-directory=";
const NOWHERE: &[&str] = &["/dev/null", "/dev/stdout", "/dev/stderr", "/dev/tty", "nul", "$null"];
const HOME_NAMES: &[&str] = &["$home", "${home}", "$env:userprofile", "%userprofile%"];
const VARIABLES: &[char] = &['$', '%', '&', '@'];
const CONTINUATIONS: &[&str] = &["\\\r\n", "\\\n", "`\r\n", "`\n"];
const ENDS: &[char] = &[';', '\n', '(', ')'];
const HERE_STRINGS: &[&str] = &["@'", "@\""];

#[derive(Default)]
struct Spoken {
    words: Vec<String>,
    written: Vec<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum WordRole {
    #[default]
    Said,
    Written,
    Fed,
}

#[derive(Default)]
struct ShellReader {
    done: Vec<Spoken>,
    now: Spoken,
    word: String,
    begun: bool,
    quote: Option<char>,
    role: WordRole,
}

impl ShellReader {
    fn take(&mut self, letter: char) {
        match self.quote {
            Some(quote) if letter == quote => self.quote = None,
            Some(_) => self.word.push(letter),
            None => self.read(letter),
        }
    }

    fn aiming(&self) -> bool {
        self.role == WordRole::Written && !self.begun
    }

    fn ends(&self, letter: char) -> bool {
        match letter {
            '|' | '&' => !self.aiming(),
            '{' | '}' => !self.begun,
            _ => ENDS.contains(&letter),
        }
    }

    fn read(&mut self, letter: char) {
        match letter {
            '"' | '\'' => (self.quote, self.begun) = (Some(letter), true),
            '>' => self.aim(WordRole::Written),
            '<' => self.aim(WordRole::Fed),
            ' ' | '\t' | '\r' => self.close(),
            _ if self.ends(letter) => self.end(),
            '|' => {}
            _ => self.add(letter),
        }
    }

    fn add(&mut self, letter: char) {
        self.begun = true;
        self.word.push(letter);
    }

    fn aim(&mut self, role: WordRole) {
        let descriptor = self.word == "*" || self.word.chars().all(|letter| letter.is_ascii_digit());
        if descriptor {
            (self.word, self.begun) = (String::new(), false);
        }
        self.close();
        self.role = role;
    }

    fn close(&mut self) {
        if !self.begun {
            return;
        }
        let word = std::mem::take(&mut self.word);
        match self.role {
            WordRole::Said => self.now.words.push(word),
            WordRole::Written => self.now.written.push(word),
            WordRole::Fed => {}
        }
        (self.role, self.begun) = (WordRole::Said, false);
    }

    fn end(&mut self) {
        self.close();
        self.role = WordRole::Said;
        self.done.push(std::mem::take(&mut self.now));
    }
}

struct Body {
    mark: String,
    alone: bool,
}

impl Body {
    fn begun(line: &str) -> Option<Self> {
        let written = line.trim_end();
        if let Some(opened) = HERE_STRINGS.iter().find(|opened| written.ends_with(**opened)) {
            return Some(Self { mark: opened.chars().rev().collect(), alone: false });
        }
        let (_, behind) = written.split_once("<<")?;
        let named = behind.trim_start_matches('-').trim_start();
        let word = named.split([' ', ';', '|', '&', '>', ')']).next()?;
        let mark = word.trim_matches(['"', '\'', '\\']);
        mark.starts_with(|first: char| first.is_alphabetic() || first == '_')
            .then(|| Self { mark: mark.to_owned(), alone: true })
    }

    fn over<'line>(&self, line: &'line str) -> Option<&'line str> {
        let rest = line.trim_start().strip_prefix(&self.mark)?;
        (!self.alone || rest.trim().is_empty()).then_some(rest)
    }
}

fn remarked(line: &str) -> bool {
    line.trim_start().starts_with('#')
}

fn unopened(line: &str) -> &str {
    HERE_STRINGS.iter().find_map(|opened| line.trim_end().strip_suffix(opened)).unwrap_or(line)
}

fn bodiless(command: &str) -> String {
    let joined = CONTINUATIONS.iter().fold(command.to_owned(), |text, mark| text.replace(mark, " "));
    let lines: Vec<&str> = joined.lines().collect();
    let (mut kept, mut at) = (Vec::new(), 0_usize);
    while let Some(line) = lines.get(at) {
        at = at.saturating_add(1);
        if remarked(line) {
            continue;
        }
        let body = Body::begun(line);
        let later = body.and_then(|body| {
            lines.iter().enumerate().skip(at).find_map(|(index, later)| body.over(later).map(|rest| (index, rest)))
        });
        let Some((index, rest)) = later else {
            kept.push(*line);
            continue;
        };
        kept.extend([unopened(line), rest]);
        at = index.saturating_add(1);
    }
    kept.join("\n")
}

fn commands(command: &str) -> Vec<Spoken> {
    let mut reader = ShellReader::default();
    bodiless(command).chars().for_each(|letter| reader.take(letter));
    reader.end();
    reader.done
}

fn assigned(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|letter| letter.is_alphanumeric() || letter == '_')
    })
}

#[derive(Default)]
struct ShellCall<'word> {
    name: String,
    arguments: &'word [String],
}

fn called(words: &[String]) -> Option<ShellCall<'_>> {
    let lead = |word: &&String| LEADS.contains(&word.to_lowercase().as_str()) || assigned(word);
    let at = words.iter().take_while(lead).count();
    let (first, arguments) = words.get(at..)?.split_first()?;
    let program = first.to_lowercase().replace('\\', "/");
    let name = program.rsplit('/').next().unwrap_or(&program);
    Some(ShellCall { name: name.strip_suffix(".exe").unwrap_or(name).to_owned(), arguments })
}

fn lowered(word: &str) -> String {
    word.trim_end_matches(',').to_lowercase()
}

fn positional<'word>(name: &str, arguments: &'word [String]) -> Vec<&'word str> {
    let mut found = Vec::new();
    let mut words = arguments.iter();
    while let Some(word) = words.next() {
        let said = lowered(word);
        let switch = PROMPT_COMMANDS.contains(&name) && word.len() == 2 && word.starts_with('/');
        if ASIDE.contains(&said.as_str()) || DESTINATIONS.contains(&said.as_str()) {
            let _value = words.next();
        } else if !switch && !word.starts_with('-') {
            found.push(word.trim_end_matches(','));
        }
    }
    found
}

fn destination(arguments: &[String]) -> Option<&str> {
    let set = arguments.iter().find_map(|word| word.strip_prefix(DESTINATION_SET));
    let named = arguments.iter().position(|word| DESTINATIONS.contains(&lowered(word).as_str()));
    set.or_else(|| arguments.get(named?.saturating_add(1)).map(String::as_str))
}

fn changed<'word>(name: &str, arguments: &'word [String]) -> Vec<&'word str> {
    let (named, plain) = (destination(arguments), positional(name, arguments));
    if COPIERS.contains(&name) {
        let last = plain.last().filter(|_| plain.len() > 1).copied();
        return named.or(last).into_iter().collect();
    }
    if FILLERS.contains(&name) {
        return plain.into_iter().take(1).collect();
    }
    if CHANGERS.contains(&name) { plain.into_iter().chain(named).collect() } else { Vec::new() }
}

fn seen(word: &str) -> Option<String> {
    let said = lowered(word);
    if let Some(rest) = HOME_NAMES.iter().find_map(|home| said.strip_prefix(home)) {
        return Some(format!("~{rest}"));
    }
    let hidden = said.is_empty() || NOWHERE.contains(&said.as_str()) || said.starts_with(VARIABLES);
    (!hidden).then(|| word.to_owned())
}

fn moved(from: Option<&str>, name: &str, arguments: &[String]) -> Option<String> {
    let to = positional(name, arguments).first().copied().and_then(seen)?;
    (from.is_some() || absolute(&to)).then(|| placed(from.unwrap_or_default(), &to))
}

#[must_use]
pub fn outside(grounds: &Grounds, stand: Option<&str>, command: &str) -> Option<String> {
    let mut here = stand.map(str::to_owned);
    for spoken in commands(command) {
        let ShellCall { name, arguments } = called(&spoken.words).unwrap_or_default();
        let script = arguments.iter().position(|word| SCRIPT_OPTIONS.contains(&lowered(word).as_str()));
        if let Some(at) = script.filter(|_| SHELLS.contains(&name.as_str())) {
            let nested = arguments.get(at.saturating_add(1)..).unwrap_or_default().join(" ");
            if let Some(found) = outside(grounds, here.as_deref(), &nested) {
                return Some(found);
            }
        }
        let targets = spoken.written.iter().map(String::as_str).chain(changed(&name, arguments));
        let held = |word: &str| seen(word).is_none_or(|place| grounds.hold(here.as_deref(), &place));
        if let Some(found) = targets.into_iter().find(|word| !held(word)) {
            return Some(found.to_owned());
        }
        if MOVES.contains(&name.as_str()) {
            here = moved(here.as_deref(), &name, arguments);
        }
    }
    None
}

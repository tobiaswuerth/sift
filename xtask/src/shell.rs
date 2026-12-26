use std::ops::Range;

use crate::bodies::{handed, here_string};
use crate::cursor::Cursor;
use crate::drafts::{Draft, Quoting, Spoken, WordRole};
use crate::signs::{Sign, Tongue, plain_sign, quoted_sign, straightened};

const NAME_LEADS: &[char] = &['$', '@'];
const ARRAY_LEAD: &str = "@";
pub const HERE: &str = "$(pwd)";
pub const TOP_OF_TREE: &str = "$(top)";
const HERE_COMMANDS: &[&str] = &["pwd", "get-location"];
const TOP_COMMAND: &str = "git rev-parse --show-toplevel";
const SAYING: &str = "echo";
const SAYING_OPTIONS: &[&str] = &["-n", "-e", "-E"];
const POURING: &str = "cat";

pub enum ShellStep {
    Enter,
    Leave,
    Command(Spoken),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bracket {
    Group,
    Block,
    Call,
    Substitution,
    Backtick,
}

impl Bracket {
    const fn end(self) -> char {
        match self {
            Self::Group | Self::Call | Self::Substitution => ')',
            Self::Block => '}',
            Self::Backtick => '`',
        }
    }
}

struct Opened {
    bracket: Bracket,
    outer: Draft,
    since: usize,
    scoped: bool,
}

struct ShellReader<'text> {
    cursor: Cursor<'text>,
    tongue: Tongue,
    done: Vec<ShellStep>,
    line: usize,
    draft: Draft,
    opened: Vec<Opened>,
    coded: bool,
}

fn said(only: &Spoken) -> Option<String> {
    let line = only.words.join(" ").to_lowercase();
    let (first, rest) = only.words.split_first()?;
    if line == TOP_COMMAND {
        return Some(TOP_OF_TREE.to_owned());
    }
    if HERE_COMMANDS.contains(&line.as_str()) {
        return Some(HERE.to_owned());
    }
    if first == POURING && rest.is_empty() {
        return only
            .bodies
            .first()
            .filter(|_| only.bodies.len() == 1)
            .map(|body| body.trim_end_matches('\n').to_owned());
    }
    let words: Vec<&str> = rest.iter().map(String::as_str).skip_while(|word| SAYING_OPTIONS.contains(word)).collect();
    (first == SAYING).then(|| words.join(" "))
}

fn told(steps: &[ShellStep], since: usize) -> String {
    let mut commands = steps.iter().filter_map(|step| match step {
        ShellStep::Command(spoken) => Some(spoken),
        ShellStep::Enter | ShellStep::Leave => None,
    });
    let only = commands.next().filter(|_| commands.next().is_none());
    only.and_then(said).unwrap_or_else(|| format!("$({since}-{})", since.saturating_add(steps.len())))
}

#[must_use]
pub fn unknown(word: &str) -> Option<Range<usize>> {
    let (since, until) = word.strip_prefix("$(")?.strip_suffix(')')?.split_once('-')?;
    Some(since.parse().ok()?..until.parse().ok()?)
}

fn aside(cursor: &mut Cursor<'_>, sign: Sign) -> Option<bool> {
    if matches!(sign, Sign::Comment) {
        cursor.skip_to("\n");
        return Some(false);
    }
    if matches!(sign, Sign::Remark) {
        cursor.skip_past("#>");
        return Some(false);
    }
    matches!(sign, Sign::Coded).then_some(true)
}

impl ShellReader<'_> {
    fn end(&mut self) {
        self.done.extend(self.draft.finish().map(ShellStep::Command));
    }

    fn open(&mut self, bracket: Bracket) {
        let mut outer = if bracket == Bracket::Call { Draft::default() } else { std::mem::take(&mut self.draft) };
        outer.role = if bracket == Bracket::Group { WordRole::Said } else { outer.role };
        let scoped = self.tongue == Tongue::Posix && !matches!(bracket, Bracket::Call | Bracket::Block);
        self.opened.push(Opened { bracket, outer, since: self.done.len(), scoped });
        if bracket == Bracket::Call {
            self.draft.close();
        }
        if scoped {
            self.done.push(ShellStep::Enter);
        }
    }

    fn shut(&mut self, letter: char) {
        let Some(opened) = self.opened.pop_if(|opened| opened.bracket.end() == letter) else {
            return self.end();
        };
        let Opened { bracket, outer, since, scoped } = opened;
        if bracket == Bracket::Call {
            return self.draft.close();
        }
        self.end();
        self.draft = outer;
        if scoped {
            self.done.push(ShellStep::Leave);
        }
        let argument = bracket == Bracket::Group && !self.draft.spoken.words.is_empty();
        if argument || matches!(bracket, Bracket::Substitution | Bracket::Backtick) {
            self.draft.append(&told(self.done.get(since..).unwrap_or_default(), since));
        }
    }

    fn act(&mut self, sign: Sign) {
        match sign {
            Sign::Letter(letter) => self.draft.add(letter),
            Sign::Escape => self.draft.escape(&mut self.cursor),
            Sign::Backslashes => self.draft.append("\\\\"),
            Sign::Continued => {}
            Sign::Quote(mark) => self.begin(mark),
            Sign::Escaping => self.draft.begin_quote(Quoting::Escaping),
            Sign::Unquote => self.draft.quote = None,
            Sign::Substitution => self.open(Bracket::Substitution),
            Sign::Tick | Sign::Comment | Sign::Remark | Sign::Coded => self.pass(sign),
            Sign::Mark(letter) => self.divide(letter),
        }
    }

    fn pass(&mut self, sign: Sign) {
        if let Some(coded) = aside(&mut self.cursor, sign) {
            self.coded |= coded;
            if matches!(sign, Sign::Remark) {
                self.draft.close();
            }
            return;
        }
        let inner = self.opened.last().is_some_and(|opened| opened.bracket == Bracket::Backtick);
        if self.tongue == Tongue::PowerShell && self.cursor.continued() {
            self.draft.close();
        } else if self.tongue == Tongue::PowerShell {
            self.draft.escape(&mut self.cursor);
        } else if inner {
            self.shut('`');
        } else {
            self.open(Bracket::Backtick);
        }
    }

    fn begin(&mut self, letter: char) {
        let stands = self.tongue == Tongue::PowerShell && self.draft.word == ARRAY_LEAD;
        let Some(cut) = here_string(self.cursor.rest, letter).filter(|_| stands) else {
            return self.draft.begin_quote(if letter == '"' { Quoting::Open } else { Quoting::Literal });
        };
        self.draft.word.clear();
        if letter == '"' && !cut.taken.is_empty() {
            self.cursor.skip_past("\n");
            self.draft.begin_quote(Quoting::Here);
        } else {
            self.cursor.rest = cut.rest;
            self.draft.word.push_str(cut.taken);
        }
    }

    fn divide(&mut self, letter: char) {
        match letter {
            '(' => bracket(self),
            ')' => self.shut(letter),
            '{' | '}' => self.brace(letter),
            '<' | '>' => self.draft.redirect(&mut self.cursor, letter),
            _ => self.separate(letter),
        }
    }

    fn brace(&mut self, letter: char) {
        let parting = letter == '}' || self.cursor.rest.starts_with(char::is_whitespace);
        if letter == '}' && self.draft.braces > 0 {
            self.draft.brace(letter);
        } else if self.tongue == Tongue::PowerShell {
            self.block(letter);
        } else if parting && !self.draft.begun {
            self.end();
        } else {
            self.draft.brace(letter);
        }
    }

    fn block(&mut self, letter: char) {
        if letter == '}' {
            self.shut(letter);
        } else if !self.draft.begun || !self.draft.word.ends_with(NAME_LEADS) {
            self.draft.close();
            self.open(Bracket::Block);
        } else {
            self.draft.brace(letter);
        }
    }

    fn separate(&mut self, letter: char) {
        let called = self.opened.last().is_some_and(|opened| opened.bracket == Bracket::Call);
        match letter {
            ',' => comma(self),
            ' ' | '\t' | '\r' => self.draft.close(),
            '\n' if called => self.draft.close(),
            '\n' => {
                self.end();
                attach(self.done.get_mut(self.line..).unwrap_or_default(), &mut self.cursor);
                self.line = self.done.len();
            }
            ';' | '&' | '|' => join(self, letter),
            _ => self.draft.add(letter),
        }
    }
}

fn bracket(reader: &mut ShellReader<'_>) {
    let assigning = reader.tongue == Tongue::PowerShell && reader.draft.word.ends_with('=');
    if reader.draft.begun && reader.draft.word == ARRAY_LEAD {
        reader.draft.word.clear();
        reader.draft.begun = false;
    } else if assigning {
        reader.draft.close();
    }
    let called = reader.draft.begun;
    reader.open(if called { Bracket::Call } else { Bracket::Group });
}

fn comma(reader: &mut ShellReader<'_>) {
    let called = reader.opened.last().is_some_and(|opened| opened.bracket == Bracket::Call);
    let listing = reader.tongue == Tongue::PowerShell && reader.draft.begun && !called;
    if reader.draft.braces == 0 && !listing {
        return reader.draft.close();
    }
    reader.draft.add(',');
    if reader.draft.braces == 0 {
        reader.cursor.rest = reader.cursor.rest.trim_start_matches([' ', '\t']);
    }
}

fn join(reader: &mut ShellReader<'_>, letter: char) {
    reader.end();
    if letter == '&' {
        reader.draft.spoken.chained = reader.cursor.took("&");
    } else if letter == '|' {
        let piped = !reader.cursor.took("|");
        reader.draft.spoken.source = last(&reader.done).filter(|_| piped);
    }
}

fn last(steps: &[ShellStep]) -> Option<usize> {
    steps.iter().rposition(|step| matches!(step, ShellStep::Command(_)))
}

fn attach(steps: &mut [ShellStep], cursor: &mut Cursor<'_>) {
    for step in steps {
        let ShellStep::Command(spoken) = step else { continue };
        for mark in std::mem::take(&mut spoken.marks) {
            if let Some(cut) = handed(cursor.rest, &mark) {
                spoken.bodies.push(cut.taken.to_owned());
                spoken.expanded.extend(mark.expanded.then(|| cut.taken.to_owned()));
                cursor.rest = cut.rest;
            }
        }
    }
}

fn read(text: &str, tongue: Tongue, quote: Option<Quoting>) -> Option<Vec<ShellStep>> {
    let (cursor, draft) = (Cursor { rest: text }, Draft { quote, ..Draft::default() });
    let mut reader = ShellReader { cursor, tongue, done: Vec::new(), line: 0, draft, opened: Vec::new(), coded: false };
    while let Some(letter) = reader.cursor.letter().map(|letter| straightened(tongue, letter)) {
        let sign = match reader.draft.quote {
            Some(quoting) => quoted_sign(tongue, quoting, letter, &mut reader.cursor),
            None => plain_sign(tongue, &reader.draft, letter, &mut reader.cursor),
        };
        reader.act(sign);
    }
    let whole = reader.draft.quote == quote && reader.opened.is_empty() && !reader.coded;
    reader.end();
    whole.then_some(reader.done)
}

#[must_use]
pub fn steps(text: &str, tongue: Tongue) -> Option<Vec<ShellStep>> {
    read(text, tongue, None)
}

#[must_use]
pub fn expansions(body: &str) -> Option<Vec<ShellStep>> {
    read(body, Tongue::Posix, Some(Quoting::Body))
}

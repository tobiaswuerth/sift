use crate::bodies::{handed, here_string};
use crate::cursor::Cursor;
use crate::drafts::{Draft, Quoting, Spoken, WordRole};
use crate::signs::{Sign, Tongue, plain_sign, quoted_sign, straightened};

const BLOCK_LEADS: &[&str] = &["%", "?"];
const ARRAY_LEAD: &str = "@";
pub const HERE: &str = "$(pwd)";
pub const TOP_OF_TREE: &str = "$(top)";
const UNKNOWN_TEXT: &str = "$()";
const HERE_COMMANDS: &[&str] = &["pwd", "get-location"];
const TOP_COMMAND: &str = "git rev-parse --show-toplevel";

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

fn told(steps: &[ShellStep]) -> &'static str {
    let mut commands = steps.iter().filter_map(|step| match step {
        ShellStep::Command(spoken) => Some(spoken.words.join(" ").to_lowercase()),
        ShellStep::Enter | ShellStep::Leave => None,
    });
    match (commands.next().as_deref(), commands.next()) {
        (Some(TOP_COMMAND), None) => TOP_OF_TREE,
        (Some(command), None) if HERE_COMMANDS.contains(&command) => HERE,
        _ => UNKNOWN_TEXT,
    }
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
        self.opened.push(Opened { bracket, outer, since: self.done.len() });
        match bracket {
            Bracket::Call => self.draft.close(),
            Bracket::Block => {}
            Bracket::Group | Bracket::Substitution | Bracket::Backtick => self.done.push(ShellStep::Enter),
        }
    }

    fn shut(&mut self, letter: char) {
        let Some(Opened { bracket, outer, since }) = self.opened.pop_if(|opened| opened.bracket.end() == letter) else {
            return self.end();
        };
        if bracket == Bracket::Call {
            return self.draft.close();
        }
        self.end();
        self.draft = outer;
        if bracket != Bracket::Block {
            self.done.push(ShellStep::Leave);
        }
        let argument = bracket == Bracket::Group && !self.draft.spoken.words.is_empty();
        if argument || matches!(bracket, Bracket::Substitution | Bracket::Backtick) {
            self.draft.append(told(self.done.get(since..).unwrap_or_default()));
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
            return;
        }
        let inner = self.opened.last().is_some_and(|opened| opened.bracket == Bracket::Backtick);
        if self.cursor.continued() {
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
        if let Some(cut) = here_string(self.cursor.rest, letter).filter(|_| stands) {
            self.cursor.rest = cut.rest;
            self.draft.word = cut.taken.to_owned();
            return;
        }
        self.draft.begin_quote(if letter == '"' { Quoting::Open } else { Quoting::Literal });
    }

    fn divide(&mut self, letter: char) {
        match letter {
            '(' if !self.draft.begun => self.open(Bracket::Group),
            '(' if self.draft.word == ARRAY_LEAD => {
                self.draft.word.clear();
                self.draft.begun = false;
                self.open(Bracket::Group);
            }
            '(' => self.open(Bracket::Call),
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
        } else if !self.draft.begun || BLOCK_LEADS.contains(&self.draft.word.as_str()) {
            self.draft.close();
            self.open(Bracket::Block);
        } else {
            self.draft.brace(letter);
        }
    }

    fn separate(&mut self, letter: char) {
        let called = self.opened.last().is_some_and(|opened| opened.bracket == Bracket::Call);
        match letter {
            ',' if self.draft.braces > 0 => self.draft.add(letter),
            ' ' | '\t' | '\r' | ',' => self.draft.close(),
            '\n' if called => self.draft.close(),
            '\n' => {
                self.end();
                attach(self.done.get_mut(self.line..).unwrap_or_default(), &mut self.cursor);
                self.line = self.done.len();
            }
            ';' | '&' => self.end(),
            '|' => {
                self.end();
                let piped = !self.cursor.took("|");
                self.draft.spoken.source = last(&self.done).filter(|_| piped);
            }
            _ => self.draft.add(letter),
        }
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
                cursor.rest = cut.rest;
            }
        }
    }
}

#[must_use]
pub fn steps(text: &str, tongue: Tongue) -> Option<Vec<ShellStep>> {
    let (cursor, draft) = (Cursor { rest: text }, Draft::default());
    let mut reader = ShellReader { cursor, tongue, done: Vec::new(), line: 0, draft, opened: Vec::new(), coded: false };
    while let Some(letter) = reader.cursor.letter().map(|letter| straightened(tongue, letter)) {
        let sign = match reader.draft.quote {
            Some(quoting) => quoted_sign(tongue, quoting, letter, &mut reader.cursor),
            None => plain_sign(tongue, &reader.draft, letter, &mut reader.cursor),
        };
        reader.act(sign);
    }
    let whole = reader.draft.quote.is_none() && reader.opened.is_empty() && !reader.coded;
    reader.end();
    whole.then_some(reader.done)
}

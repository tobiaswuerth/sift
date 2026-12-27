use crate::bodies::{Mark, marked};
use crate::cursor::Cursor;
use crate::spreads::spread;

#[derive(Clone, Debug, Default)]
pub struct Spoken {
    pub words: Vec<String>,
    pub bodies: Vec<String>,
    pub expanded: Vec<String>,
    pub marks: Vec<Mark>,
    pub source: Option<usize>,
    pub unread: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum WordRole {
    #[default]
    Said,
    Aside,
    Body,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Quoting {
    Literal,
    Escaping,
    Open,
    Body,
    Here,
}

#[derive(Default)]
pub struct Draft {
    pub spoken: Spoken,
    pub word: String,
    pub begun: bool,
    pub role: WordRole,
    pub quote: Option<Quoting>,
    pub braces: usize,
    pub joints: Vec<usize>,
}

impl Spoken {
    #[must_use]
    pub const fn silent(&self) -> bool {
        !self.unread && self.words.is_empty() && self.bodies.is_empty() && self.marks.is_empty()
    }
}

impl Draft {
    pub fn add(&mut self, letter: char) {
        self.begun = true;
        self.word.push(letter);
    }

    pub fn append(&mut self, text: &str) {
        self.begun = true;
        self.word.push_str(text);
    }

    pub const fn begin_quote(&mut self, quoting: Quoting) {
        (self.quote, self.begun) = (Some(quoting), true);
    }

    pub fn close(&mut self) {
        if !std::mem::take(&mut self.begun) {
            return;
        }
        let word = std::mem::take(&mut self.word);
        self.braces = 0;
        let joints = std::mem::take(&mut self.joints);
        match std::mem::take(&mut self.role) {
            WordRole::Said => match spread(&word, joints) {
                Some(words) => self.spoken.words.extend(words),
                None => self.spoken.unread = true,
            },
            WordRole::Body => self.spoken.bodies.push(word),
            WordRole::Aside => {}
        }
    }

    pub fn escape(&mut self, cursor: &mut Cursor<'_>) {
        if let Some(letter) = cursor.letter() {
            self.add(letter);
        }
    }

    fn aim(&mut self, role: WordRole) {
        if self.word == "*" || self.word.chars().all(|letter| letter.is_ascii_digit()) {
            self.word.clear();
            self.begun = false;
        }
        self.close();
        self.role = role;
    }

    pub fn finish(&mut self) -> Option<Spoken> {
        self.close();
        self.role = WordRole::Said;
        (!self.spoken.silent()).then(|| std::mem::take(self).spoken)
    }

    pub fn brace(&mut self, letter: char) {
        self.braces = if letter == '{' { self.braces.saturating_add(1) } else { self.braces.saturating_sub(1) };
        self.add(letter);
    }

    fn begin_document(&mut self, cursor: &mut Cursor<'_>) {
        self.aim(WordRole::Aside);
        if let Some(found) = marked(cursor.rest) {
            self.spoken.marks.push(found.mark);
            cursor.rest = found.rest;
            self.role = WordRole::Said;
        }
    }

    pub fn redirect(&mut self, cursor: &mut Cursor<'_>, letter: char) {
        let feeds = letter == '<';
        if feeds && cursor.took("<<") {
            return self.aim(WordRole::Body);
        }
        if feeds && cursor.took("<") {
            return self.begin_document(cursor);
        }
        self.aim(WordRole::Aside);
        let _again = cursor.took(">") || cursor.took("|");
        let descriptor = |next: char| next == '-' || next.is_ascii_digit();
        if cursor.took("&") && cursor.rest.starts_with(descriptor) {
            cursor.rest = cursor.rest.trim_start_matches(descriptor);
            self.role = WordRole::Said;
        }
    }
}

use std::borrow::Cow;

use super::entities::plain;

pub(super) struct Began<'a> {
    pub(super) name: &'a str,
    attributes: &'a str,
}

pub(super) enum Bit<'a> {
    Said(&'a str),
    Opened(Began<'a>),
    Closed(&'a str),
}

const MOST_ASTRAY: usize = 8;
const REMARK_OPENS: &str = "/*";
const REMARK_CLOSES: &str = "*/";
const ADDRESS_OPENS: &str = "url";

pub(super) struct Markup<'a> {
    rest: &'a str,
    astray: usize,
}

impl<'a> Markup<'a> {
    pub(super) const fn new(text: &'a str) -> Self {
        Self { rest: text, astray: 0 }
    }

    pub(super) fn skip_past(&mut self, name: &str) {
        let at = self.closing_of(name).unwrap_or(self.rest.len());
        self.rest = self.rest.get(at..).unwrap_or_default();
    }

    pub(super) fn upto(&mut self, name: &str) -> Option<&'a str> {
        let (said, rest) = self.rest.split_at_checked(self.closing_of(name)?)?;
        self.rest = rest;
        Some(said)
    }

    fn closing_of(&self, name: &str) -> Option<usize> {
        let mut from = 0_usize;
        while let Some(found) = self.rest.get(from..).and_then(|tail| tail.find("</")) {
            let at = from.saturating_add(found);
            let after = self.rest.get(at.saturating_add(2)..).unwrap_or_default();
            let named = after.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name));
            let ended = after.get(name.len()..).and_then(|rest| rest.chars().next());
            if named && ended.is_none_or(|letter| letter == '>' || letter == '/' || letter.is_whitespace()) {
                return Some(at);
            }
            from = at.saturating_add(2);
        }
        None
    }

    fn skip_comment(&mut self) {
        let mut from = 0;
        while let Some(found) = self.rest.get(from..).and_then(|tail| tail.find("--")) {
            let dashes = from.saturating_add(found);
            let after = self.rest.get(dashes.saturating_add(2)..).unwrap_or_default();
            if let Some(rest) = after.strip_prefix('>').or_else(|| after.strip_prefix("!>")) {
                self.rest = rest;
                return;
            }
            from = dashes.saturating_add(1);
        }
        self.rest = "";
    }

    fn skip_to(&mut self, end: &str) {
        let after = self.rest.find(end).map(|at| at.saturating_add(end.len()));
        self.rest = after.and_then(|at| self.rest.get(at..)).unwrap_or_default();
    }

    fn said(&mut self, length: usize) -> Bit<'a> {
        let (text, rest) = self.rest.split_at_checked(length).unwrap_or((self.rest, ""));
        self.rest = rest;
        Bit::Said(text)
    }

    fn tagged(&mut self) -> Bit<'a> {
        let inside = self.rest.get(1..).unwrap_or_default();
        let quoted = if self.astray < MOST_ASTRAY { closing(inside) } else { None };
        self.astray = self.astray.saturating_add(usize::from(quoted.is_none()));
        let end = quoted.or_else(|| inside.find('>')).unwrap_or(inside.len());
        let body = inside.get(..end).unwrap_or_default();
        self.rest = inside.get(end.saturating_add(1)..).unwrap_or_default();
        let closed = body.strip_prefix('/');
        let named = closed.unwrap_or(body);
        let length = named.find(|letter: char| letter.is_whitespace() || letter == '/').unwrap_or(named.len());
        let (name, attributes) = named.split_at_checked(length).unwrap_or((named, ""));
        if closed.is_some() { Bit::Closed(name) } else { Bit::Opened(Began { name, attributes }) }
    }
}

impl<'a> Iterator for Markup<'a> {
    type Item = Bit<'a>;

    fn next(&mut self) -> Option<Bit<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            if self.rest.starts_with("<!--") {
                self.skip_comment();
            } else if self.rest.starts_with("<!") || self.rest.starts_with("<?") {
                self.skip_to(">");
            } else if begins_tag(self.rest) {
                return Some(self.tagged());
            } else {
                let first = self.rest.chars().next().map_or(0, char::len_utf8);
                let next = self.rest.get(first..).and_then(|after| after.find('<'));
                return Some(self.said(next.map_or(self.rest.len(), |at| at.saturating_add(first))));
            }
        }
    }
}

fn begins_tag(text: &str) -> bool {
    let Some(inside) = text.strip_prefix('<') else { return false };
    let mut letters = inside.chars();
    match letters.next() {
        Some('/') => letters.next().is_some_and(|letter| letter.is_ascii_alphabetic()),
        Some(letter) => letter.is_ascii_alphabetic(),
        None => false,
    }
}

fn closing(inside: &str) -> Option<usize> {
    let (mut quote, mut begins) = (None, false);
    for (at, letter) in inside.char_indices() {
        if let Some(open) = quote {
            quote = (letter != open).then_some(open);
            continue;
        }
        match letter {
            '>' => return Some(at),
            '"' | '\'' if begins => (quote, begins) = (Some(letter), false),
            '=' => begins = !begins,
            _ => begins = begins && letter.is_whitespace(),
        }
    }
    None
}

impl<'a> Began<'a> {
    pub(super) fn closes_itself(&self) -> bool {
        let Some(before) = self.attributes.trim_end().strip_suffix('/') else { return false };
        let last = before.rsplit(char::is_whitespace).find(|word| !word.is_empty()).unwrap_or_default();
        !last.contains('=') || last.ends_with(['"', '\''])
    }

    pub(super) fn declared(&self, property: &str) -> Option<String> {
        let written = plain(self.attribute("style")?);
        let style = uncommented(&written);
        let mut declared = style.split(';').rev().filter_map(|declared| declared.split_once(':'));
        let (_, value) = declared.find(|(name, _)| name.trim().eq_ignore_ascii_case(property))?;
        value.split('!').next().map(|value| value.trim().to_owned())
    }

    pub(super) fn attribute(&self, wanted: &str) -> Option<&'a str> {
        let mut rest = self.attributes.trim_start();
        while !rest.is_empty() {
            let length = rest.find(|letter: char| letter.is_whitespace() || letter == '=').unwrap_or(rest.len());
            let (name, after) = rest.split_at_checked(length).unwrap_or((rest, ""));
            let Valued { value, left } = value_of(after.trim_start());
            if name.eq_ignore_ascii_case(wanted) {
                return Some(value);
            }
            if name.is_empty() && value.is_empty() {
                return None;
            }
            rest = left.trim_start();
        }
        None
    }
}

struct Valued<'a> {
    value: &'a str,
    left: &'a str,
}

fn value_of(after: &str) -> Valued<'_> {
    let Some(given) = after.strip_prefix('=').map(str::trim_start) else { return Valued { value: "", left: after } };
    let quote = given.chars().next().filter(|letter| matches!(letter, '"' | '\''));
    let Some(quote) = quote else {
        let length = given.find(char::is_whitespace).unwrap_or(given.len());
        let (value, left) = given.split_at_checked(length).unwrap_or((given, ""));
        return Valued { value, left };
    };
    let inner = given.get(1..).unwrap_or_default();
    let end = inner.find(quote).unwrap_or(inner.len());
    Valued { value: inner.get(..end).unwrap_or_default(), left: inner.get(end.saturating_add(1)..).unwrap_or_default() }
}

fn uncommented(style: &str) -> Cow<'_, str> {
    if !style.contains(REMARK_OPENS) {
        return Cow::Borrowed(style);
    }
    let (mut told, mut rest) = (String::with_capacity(style.len()), style);
    while let Some(at) = rest.find(['"', '\'', '(', '/']) {
        let (before, from) = rest.split_at(at);
        told.push_str(before);
        if let Some(remark) = from.strip_prefix(REMARK_OPENS) {
            rest = remark.split_once(REMARK_CLOSES).map_or("", |(_, after)| after);
            continue;
        }
        let (piece, after) = from.split_at(whole_piece(&told, from));
        told.push_str(piece);
        rest = after;
    }
    told.push_str(rest);
    Cow::Owned(told)
}

fn whole_piece(before: &str, from: &str) -> usize {
    let mut letters = from.char_indices();
    let opened = letters.next().map_or('/', |(_, letter)| letter);
    let address =
        opened == '(' && before.get(before.len().saturating_sub(ADDRESS_OPENS.len())..).is_some_and(is_address);
    let ends = match opened {
        '(' if address && !from.trim_start_matches(['(', ' ']).starts_with(['"', '\'']) => ')',
        '"' | '\'' => opened,
        _ => return 1,
    };
    let mut escaped = false;
    for (at, letter) in letters {
        if !escaped && letter == ends {
            return at.saturating_add(1);
        }
        escaped = letter == '\\' && !escaped;
    }
    from.len()
}

const fn is_address(word: &str) -> bool {
    word.eq_ignore_ascii_case(ADDRESS_OPENS)
}

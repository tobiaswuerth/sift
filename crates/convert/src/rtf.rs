mod tokens;
mod fonts;
mod draft;
mod words;

use std::collections::BTreeMap;
use std::mem;

use sift_proto::block::Piece;

use self::draft::{RtfDraft, RtfEnding, RtfShape};
use self::fonts::RtfFonts;
use self::tokens::{RtfControl, RtfToken, RtfTokens};
use self::words::{RtfAct, RtfChange, RtfDeclared, RtfDestination, RtfMark, RtfNumbered, act};
use crate::codepage::{self, UnreadSet};
use crate::fault::ConvertFault;
use crate::html;

const MOST_RTF_DEPTH: usize = 256;
const RTF_SIGNATURE: &[u8] = b"{\\rtf";
const NOT_RICH: &str = "is not rich text that can be read";
const RTF_HEADING: &str = "heading ";
const RTF_LEVEL_RADIX: u32 = 10;
const UTF16_UNITS: i32 = 1 << 16;

#[derive(Clone, Copy)]
struct RtfGroup {
    destination: RtfDestination,
    hidden: bool,
    quiet: bool,
    font: Option<i32>,
    skips: usize,
    style: Option<i32>,
}

impl RtfGroup {
    const fn silent(&self) -> bool {
        matches!(self.destination, RtfDestination::Skipped | RtfDestination::Fonts)
            || (self.hidden && matches!(self.destination, RtfDestination::Shown))
    }
}

#[derive(Default)]
struct RtfPending {
    bytes: Vec<u8>,
    units: Vec<u16>,
    skip: usize,
}

impl RtfPending {
    fn passed<'a>(&mut self, token: RtfToken<'a>, tokens: &mut RtfTokens<'a>) -> Option<RtfToken<'a>> {
        if self.skip == 0 {
            return Some(token);
        }
        match token {
            RtfToken::Open | RtfToken::Close => {
                self.skip = 0;
                Some(token)
            }
            RtfToken::Word(control) => {
                if act(control.name) == Some(RtfAct::Change(RtfChange::Declare(RtfDeclared::Binary))) {
                    tokens.pass(control.number.map_or(0, |count| usize::try_from(count).unwrap_or(0)));
                }
                self.skip = self.skip.saturating_sub(1);
                None
            }
            RtfToken::Symbol(_) | RtfToken::Byte(_) => {
                self.skip = self.skip.saturating_sub(1);
                None
            }
            RtfToken::Text(run) => {
                let rest = run.get(self.skip..).unwrap_or_default();
                self.skip = self.skip.saturating_sub(run.len());
                (!rest.is_empty()).then_some(RtfToken::Text(rest))
            }
        }
    }

    fn drained(&mut self, page: u32) -> RtfRun {
        let mut text = String::from_utf16_lossy(&mem::take(&mut self.units));
        let bytes = mem::take(&mut self.bytes);
        if bytes.is_empty() {
            return RtfRun { text, unread: bytes };
        }
        let Some(read) = codepage::decoded(page, &bytes) else { return RtfRun { text, unread: bytes } };
        text.push_str(&read);
        RtfRun { text, unread: Vec::new() }
    }
}

struct RtfRun {
    text: String,
    unread: Vec<u8>,
}

impl RtfRun {
    fn plain(mut self) -> String {
        self.text.extend(self.unread.iter().filter(|byte| byte.is_ascii()).map(|byte| char::from(*byte)));
        self.text
    }
}

#[derive(Default)]
struct RtfVoice {
    draft: RtfDraft,
    web: Option<String>,
    note: String,
    named: String,
    styles: BTreeMap<i32, u8>,
    begun: bool,
}

impl RtfVoice {
    fn say(&mut self, group: &RtfGroup, text: &str) {
        match group.destination {
            RtfDestination::Skipped | RtfDestination::Fonts => {}
            RtfDestination::Styles => self.named.push_str(text),
            RtfDestination::Note => {
                self.begin(text);
                self.note.push_str(text);
            }
            RtfDestination::Markup => self.web.iter_mut().for_each(|web| web.push_str(text)),
            RtfDestination::Shown if group.hidden => {}
            RtfDestination::Shown => self.show(group, text),
        }
    }

    fn begin(&mut self, text: &str) {
        self.begun = self.begun || !text.trim().is_empty();
    }

    fn show(&mut self, group: &RtfGroup, text: &str) {
        match &mut self.web {
            Some(web) if !group.quiet => web.push_str(text),
            Some(_) => {}
            None => {
                self.begin(text);
                self.draft.write(text);
            }
        }
    }

    fn wrap(&mut self, group: &RtfGroup) {
        if group.destination == RtfDestination::Shown && !self.begun && self.web.is_none() {
            self.web = Some(String::new());
        }
    }

    const fn heeds(&self, group: &RtfGroup) -> bool {
        match group.destination {
            RtfDestination::Note => self.web.is_none(),
            RtfDestination::Markup => self.web.is_some(),
            RtfDestination::Shown => self.web.is_none() || !group.quiet,
            RtfDestination::Skipped | RtfDestination::Fonts | RtfDestination::Styles => false,
        }
    }

    fn end(&mut self, group: &RtfGroup, ending: RtfEnding) -> Result<(), ConvertFault> {
        match (group.destination, self.web.is_some()) {
            (RtfDestination::Note, _) => self.note.push('\n'),
            (RtfDestination::Shown | RtfDestination::Markup, true) => self.say(group, "\r\n"),
            (RtfDestination::Shown, false) => self.draft.end(ending)?,
            (RtfDestination::Markup, false)
            | (RtfDestination::Skipped | RtfDestination::Fonts | RtfDestination::Styles, _) => {}
        }
        Ok(())
    }

    fn shape(&mut self, group: &RtfGroup, shape: RtfShape) {
        if group.destination == RtfDestination::Shown {
            self.draft.shape(shape);
        }
    }

    fn shut(&mut self, closed: &RtfGroup, outer: &RtfGroup) {
        if closed.destination == RtfDestination::Note && outer.destination != RtfDestination::Note {
            self.draft.note(mem::take(&mut self.note));
        }
        if closed.destination != RtfDestination::Styles {
            return;
        }
        let name = mem::take(&mut self.named).to_ascii_lowercase();
        let Some(style) = closed.style else { return };
        let written = name.trim().strip_prefix(RTF_HEADING).map(|rest| rest.trim_end_matches(';').trim());
        let figure = written.filter(|written| written.len() == 1).and_then(|written| written.chars().next());
        let level =
            figure.and_then(|figure| figure.to_digit(RTF_LEVEL_RADIX)).map(|level| u8::try_from(level).unwrap_or(1));
        if let Some(level) = level {
            self.styles.insert(style, level);
        }
    }
}

struct RtfReader<'a> {
    tokens: RtfTokens<'a>,
    stack: Vec<RtfGroup>,
    group: RtfGroup,
    fonts: RtfFonts,
    pending: RtfPending,
    voice: RtfVoice,
    starred: bool,
    ended: bool,
    unread: Option<UnreadSet>,
}

pub(crate) struct RichText {
    pub(crate) pieces: Vec<Piece>,
    pub(crate) unread: Option<UnreadSet>,
}

pub(crate) fn parse(bytes: &[u8]) -> Result<Vec<Piece>, ConvertFault> {
    let RichText { pieces, unread } = read(bytes)?;
    unread.map_or(Ok(pieces), |set| Err(ConvertFault::Refused(format!("holds text in {set}"))))
}

pub(crate) fn read(bytes: &[u8]) -> Result<RichText, ConvertFault> {
    if !bytes.trim_ascii_start().starts_with(RTF_SIGNATURE) {
        return Err(ConvertFault::Refused(NOT_RICH.to_owned()));
    }
    let group =
        RtfGroup { destination: RtfDestination::Shown, hidden: false, quiet: false, font: None, skips: 1, style: None };
    let mut reader = RtfReader {
        tokens: RtfTokens::new(bytes),
        stack: Vec::new(),
        group,
        fonts: RtfFonts::default(),
        pending: RtfPending::default(),
        voice: RtfVoice::default(),
        starred: false,
        ended: false,
        unread: None,
    };
    while let Some(token) = reader.tokens.next().filter(|_| !reader.ended) {
        if let Some(token) = reader.pending.passed(token, &mut reader.tokens) {
            reader.step(token)?;
        }
    }
    reader.settle();
    let pieces = match reader.voice.web {
        Some(web) => html::read(&web)?,
        None => reader.voice.draft.finish()?,
    };
    Ok(RichText { pieces, unread: reader.unread })
}

impl RtfReader<'_> {
    fn step(&mut self, token: RtfToken<'_>) -> Result<(), ConvertFault> {
        match token {
            RtfToken::Text(run) if !self.group.silent() => self.pending.bytes.extend_from_slice(run),
            RtfToken::Byte(byte) if !self.group.silent() => self.pending.bytes.push(byte),
            RtfToken::Text(_) | RtfToken::Byte(_) => {}
            RtfToken::Open => {
                self.settle();
                if self.stack.len() >= MOST_RTF_DEPTH {
                    return Err(ConvertFault::Refused(format!(
                        "{NOT_RICH}: it nests deeper than {MOST_RTF_DEPTH} groups"
                    )));
                }
                self.stack.push(self.group);
                self.group.style = None;
            }
            RtfToken::Close => {
                self.settle();
                let outer = self.stack.pop().unwrap_or(self.group);
                self.voice.shut(&self.group, &outer);
                self.group = outer;
                self.ended = self.stack.is_empty();
            }
            RtfToken::Symbol(symbol) => self.sign(symbol)?,
            RtfToken::Word(control) => self.word(control)?,
        }
        Ok(())
    }

    fn settle(&mut self) {
        let page = self.fonts.page(self.group.font);
        let run = self.pending.drained(page);
        if !run.unread.is_empty() && self.voice.heeds(&self.group) {
            self.unread.get_or_insert(UnreadSet::Page(page));
        }
        self.voice.say(&self.group, &run.plain());
        self.starred = false;
    }

    fn sign(&mut self, symbol: u8) -> Result<(), ConvertFault> {
        self.settle();
        match symbol {
            b'*' => self.starred = true,
            b'~' => self.voice.say(&self.group, "\u{a0}"),
            b'_' => self.voice.say(&self.group, "-"),
            b'\\' | b'{' | b'}' => self.voice.say(&self.group, char::from(symbol).encode_utf8(&mut [0; 4])),
            b'\r' | b'\n' => self.voice.end(&self.group, RtfEnding::Paragraph)?,
            _ => {}
        }
        Ok(())
    }

    fn word(&mut self, control: RtfControl<'_>) -> Result<(), ConvertFault> {
        let found = act(control.name);
        if found == Some(RtfAct::Spell) {
            self.spell(control.number);
            return Ok(());
        }
        let starred = self.starred;
        self.settle();
        match found {
            Some(RtfAct::End(ending)) => self.voice.end(&self.group, ending)?,
            Some(RtfAct::Change(change)) => self.change(change, control.number),
            None if starred => self.enter(RtfDestination::Skipped),
            Some(RtfAct::Spell) | None => {}
        }
        Ok(())
    }

    fn change(&mut self, change: RtfChange, number: Option<i32>) {
        match change {
            RtfChange::Enter(destination) => self.enter(destination),
            RtfChange::Say(text) => self.voice.say(&self.group, text),
            RtfChange::Shape(shape) => self.voice.shape(&self.group, shape),
            RtfChange::Mark(mark) => self.mark(mark, number),
            RtfChange::Number(numbered) => self.count(numbered, number),
            RtfChange::Declare(declared) => self.declare(declared, number),
        }
    }

    fn enter(&mut self, destination: RtfDestination) {
        let free = matches!(self.group.destination, RtfDestination::Shown | RtfDestination::Note);
        let nested = destination == RtfDestination::Skipped && self.group.destination != RtfDestination::Skipped;
        if free || nested {
            self.group.destination = destination;
        }
    }

    fn spell(&mut self, number: Option<i32>) {
        if !self.pending.bytes.is_empty() {
            self.settle();
        }
        let unit = number.and_then(|number| number.checked_rem_euclid(UTF16_UNITS));
        let unit = unit.map(|unit| u16::try_from(unit).unwrap_or(u16::MAX));
        if let Some(unit) = unit.filter(|_| !self.group.silent()) {
            self.pending.units.push(unit);
        }
        self.pending.skip = self.group.skips;
    }

    fn mark(&mut self, mark: RtfMark, number: Option<i32>) {
        let on = number != Some(0);
        match mark {
            RtfMark::Hidden => self.group.hidden = on,
            RtfMark::Quiet => self.group.quiet = on,
            RtfMark::Reset => (self.group.hidden, self.group.font) = (false, None),
            RtfMark::Skips => self.group.skips = number.map_or(1, |skips| usize::try_from(skips).unwrap_or(0)),
            RtfMark::Page(page) => self.fonts.settle(page),
            RtfMark::Web if number.is_none_or(|from| from == 1) => self.voice.wrap(&self.group),
            RtfMark::Web => {}
        }
    }

    fn count(&mut self, numbered: RtfNumbered, number: Option<i32>) {
        let Some(number) = number else { return };
        match (numbered, self.group.destination) {
            (RtfNumbered::Font, RtfDestination::Fonts) => self.fonts.define(number),
            (RtfNumbered::Font, _) => self.group.font = Some(number),
            (RtfNumbered::Style, RtfDestination::Styles) => self.group.style = Some(number),
            (RtfNumbered::Style, _) => {
                if let Some(level) = self.voice.styles.get(&number).copied() {
                    self.voice.shape(&self.group, RtfShape::Heading(level));
                }
            }
            (RtfNumbered::Level, _) => self.voice.shape(&self.group, RtfShape::Level(number)),
        }
    }

    fn declare(&mut self, declared: RtfDeclared, number: Option<i32>) {
        let Some(number) = number else { return };
        let page = if number > 0 { u32::try_from(number).unwrap_or(codepage::WESTERN) } else { codepage::WESTERN };
        match declared {
            RtfDeclared::Usual => self.fonts.settle(page),
            RtfDeclared::Chosen => self.fonts.choose(number),
            RtfDeclared::Charset => self.fonts.classify(number),
            RtfDeclared::Paged if number == 0 => {}
            RtfDeclared::Paged => self.fonts.assign(page),
            RtfDeclared::Binary => self.tokens.pass(usize::try_from(number).unwrap_or(0)),
        }
    }
}

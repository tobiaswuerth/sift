use std::borrow::Cow;

use super::markup::Began;
use super::shapes::is_void;
use crate::symbols::{PicturedFont, pictured};

const FONT_FACE: &str = "face";
const INHERITED: [&str; 3] = ["inherit", "unset", ""];
const VARIABLE: &str = "var(";
const MOST_OPEN_FONTS: usize = 1 << 10;

struct FontSpan {
    name: String,
    nested: usize,
    font: Option<PicturedFont>,
}

#[derive(Default)]
pub(super) struct PageFonts {
    open: Vec<FontSpan>,
}

impl PageFonts {
    pub(super) fn enter(&mut self, element: &Began<'_>) {
        if is_void(element.name) || element.closes_itself() {
            return;
        }
        let named = family(element);
        let font = named.as_deref().and_then(pictured);
        if named.is_some() && self.open.len() < MOST_OPEN_FONTS {
            self.open.push(FontSpan { name: element.name.to_ascii_lowercase(), nested: 0, font });
        } else if let Some(span) = self.of(element.name) {
            span.nested = span.nested.saturating_add(1);
        }
    }

    pub(super) fn leave(&mut self, name: &str) {
        let Some(span) = self.of(name) else { return };
        if let Some(nested) = span.nested.checked_sub(1) {
            span.nested = nested;
        } else {
            self.open.pop();
        }
    }

    pub(super) fn drawn<'t>(&self, text: Cow<'t, str>) -> Cow<'t, str> {
        match self.open.last().and_then(|span| span.font) {
            Some(font) => Cow::Owned(text.chars().map(|letter| sign(font, letter)).collect()),
            None => text,
        }
    }

    fn of(&mut self, name: &str) -> Option<&mut FontSpan> {
        self.open.last_mut().filter(|span| span.name.eq_ignore_ascii_case(name))
    }
}

fn family(element: &Began<'_>) -> Option<String> {
    let listed =
        element.declared("font-family").or_else(|| element.declared("font").and_then(|font| after_size(&font)));
    let listed = listed.or_else(|| element.attribute(FONT_FACE).map(str::to_owned))?;
    let first = listed.split(',').next().unwrap_or_default().trim();
    let inherits = INHERITED.iter().any(|word| first.eq_ignore_ascii_case(word)) || first.starts_with(VARIABLE);
    (!inherits).then(|| first.trim_matches(['"', '\'']).to_owned())
}

fn after_size(font: &str) -> Option<String> {
    let mut words = font.split_whitespace().skip_while(|word| !is_size(word));
    words.next()?;
    Some(words.collect::<Vec<&str>>().join(" "))
}

fn is_size(word: &str) -> bool {
    word.starts_with(|first: char| first.is_ascii_digit()) && !word.chars().all(|letter| letter.is_ascii_digit())
}

fn sign(font: PicturedFont, letter: char) -> char {
    if letter.is_whitespace() {
        return letter;
    }
    u8::try_from(letter).map_or_else(|_| font.private(letter), |byte| font.drawn(byte))
}

use sift_core::num::at;

use crate::codepage::UNKNOWN;

pub(crate) const TICKED: char = '☒';
pub(crate) const UNTICKED: char = '☐';
const PRIVATE: u32 = 0xF000;
const PLACE_IN_FONT: u32 = 0xFF;
const CODE_BASE: u32 = 16;
const FIELD_BASE: u32 = 10;
const SYMBOL_FONT: &str = "symbol";
const SYMBOL_FIELD: &str = "symbol";
const DINGBATS_FONT: &str = "wingdings";
const PICTURE_FONTS: [&str; 4] = ["wingdings 2", "wingdings 3", "webdings", "zapfdingbats"];
const FIRST_LOW: u32 = 0x20;
const LOW: &str = " !∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_‾αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼";
const FIRST_HIGH: u32 = 0xA0;
const HIGH: &str = "€ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊⟨®©™∑";

struct Dingbat {
    code: u32,
    shown: char,
}

const LATER_SYMBOLS: [Dingbat; 2] = [Dingbat { code: 0xF1, shown: '⟩' }, Dingbat { code: 0xF2, shown: '∫' }];
const DINGBATS: [Dingbat; 21] = [
    Dingbat { code: 0x4A, shown: '☺' },
    Dingbat { code: 0x4C, shown: '☹' },
    Dingbat { code: 0x6C, shown: '●' },
    Dingbat { code: 0x6E, shown: '■' },
    Dingbat { code: 0x6F, shown: '□' },
    Dingbat { code: 0x71, shown: '❑' },
    Dingbat { code: 0x76, shown: '❖' },
    Dingbat { code: 0x9F, shown: '•' },
    Dingbat { code: 0xA7, shown: '▪' },
    Dingbat { code: 0xA8, shown: '◻' },
    Dingbat { code: 0xD8, shown: '➢' },
    Dingbat { code: 0xDF, shown: '←' },
    Dingbat { code: 0xE0, shown: '→' },
    Dingbat { code: 0xE1, shown: '↑' },
    Dingbat { code: 0xE2, shown: '↓' },
    Dingbat { code: 0xE8, shown: '➔' },
    Dingbat { code: 0xF0, shown: '⇨' },
    Dingbat { code: 0xFB, shown: '✗' },
    Dingbat { code: 0xFC, shown: '✓' },
    Dingbat { code: 0xFD, shown: '☒' },
    Dingbat { code: 0xFE, shown: '☑' },
];

pub(crate) fn symbol(font: Option<&str>, code: Option<&str>) -> Option<char> {
    let code = number(code?.trim(), CODE_BASE)?;
    let private = code & !PLACE_IN_FONT == PRIVATE;
    if code > PLACE_IN_FONT && !private {
        return Some(char::from_u32(code).unwrap_or(UNKNOWN));
    }
    let place = code & PLACE_IN_FONT;
    let elsewhere = || if private { None } else { char::from_u32(place) };
    let shown = pictured(font.unwrap_or_default()).map_or_else(elsewhere, |font| font.sign(place));
    Some(shown.unwrap_or(UNKNOWN))
}

pub(crate) fn of_field(instruction: &str) -> Option<char> {
    let (name, rest) = instruction.trim_start().split_once(char::is_whitespace)?;
    let rest = rest.trim();
    let (code, options) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
    let code = code.strip_prefix("0x").map_or_else(|| number(code, FIELD_BASE), |digits| number(digits, CODE_BASE));
    let code = code.filter(|_| name.eq_ignore_ascii_case(SYMBOL_FIELD))?;
    let font = options.split_once("\\f").map(|(_, font)| font.trim_start());
    let font = font.and_then(|font| {
        font.strip_prefix('"').map_or_else(|| font.split('\\').next(), |quoted| quoted.split('"').next())
    });
    symbol(font, Some(&format!("{code:x}")))
}

#[derive(Clone, Copy)]
pub(crate) enum PicturedFont {
    Symbol,
    Dingbats,
    Unlisted,
}

impl PicturedFont {
    pub(crate) fn drawn(self, byte: u8) -> char {
        let written = char::from(byte);
        if written.is_ascii_whitespace() { written } else { self.sign(u32::from(byte)).unwrap_or(UNKNOWN) }
    }

    pub(crate) fn private(self, letter: char) -> char {
        let code = u32::from(letter);
        if code & !PLACE_IN_FONT == PRIVATE { self.sign(code & PLACE_IN_FONT).unwrap_or(UNKNOWN) } else { letter }
    }

    fn sign(self, place: u32) -> Option<char> {
        match self {
            Self::Symbol => of_symbol(place),
            Self::Dingbats => among(&DINGBATS, place),
            Self::Unlisted => None,
        }
    }
}

pub(crate) fn pictured(font: &str) -> Option<PicturedFont> {
    match font.trim().to_ascii_lowercase().as_str() {
        SYMBOL_FONT => Some(PicturedFont::Symbol),
        DINGBATS_FONT => Some(PicturedFont::Dingbats),
        font => PICTURE_FONTS.contains(&font).then_some(PicturedFont::Unlisted),
    }
}

fn number(written: &str, base: u32) -> Option<u32> {
    let digits = Some(written).filter(|written| !written.is_empty())?.chars();
    digits
        .map(|digit| digit.to_digit(base))
        .try_fold(0_u32, |value, digit| value.checked_mul(base)?.checked_add(digit?))
}

fn of_symbol(code: u32) -> Option<char> {
    let held = |letters: &str, first: u32| letters.chars().nth(at(code.checked_sub(first)?));
    let known = if code < FIRST_HIGH { held(LOW, FIRST_LOW) } else { held(HIGH, FIRST_HIGH) };
    known.or_else(|| among(&LATER_SYMBOLS, code))
}

fn among(known: &[Dingbat], code: u32) -> Option<char> {
    known.iter().find(|known| known.code == code).map(|known| known.shown)
}

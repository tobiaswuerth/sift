use crate::codepage::UNKNOWN;

const PRIVATE: u32 = 0xF000;
const PLACE_IN_FONT: u32 = 0xFF;
const CODE_BASE: u32 = 16;
const SYMBOL_FONT: &str = "symbol";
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

pub(super) fn symbol(font: Option<&str>, code: Option<&str>) -> Option<char> {
    let code = number(code?.trim())?;
    let private = code & !PLACE_IN_FONT == PRIVATE;
    if code > PLACE_IN_FONT && !private {
        return Some(char::from_u32(code).unwrap_or(UNKNOWN));
    }
    let place = code & PLACE_IN_FONT;
    let font = font.unwrap_or_default().trim().to_ascii_lowercase();
    let shown = match font.as_str() {
        SYMBOL_FONT => of_symbol(place),
        DINGBATS_FONT => among(&DINGBATS, place),
        font if private || PICTURE_FONTS.contains(&font) => None,
        _ => char::from_u32(place),
    };
    Some(shown.unwrap_or(UNKNOWN))
}

fn number(written: &str) -> Option<u32> {
    let digits = Some(written).filter(|written| !written.is_empty())?.chars();
    digits
        .map(|digit| digit.to_digit(CODE_BASE))
        .try_fold(0_u32, |value, digit| value.checked_mul(CODE_BASE)?.checked_add(digit?))
}

fn of_symbol(code: u32) -> Option<char> {
    let held = |letters: &str, first: u32| {
        letters.chars().zip(first..).find(|(_, place)| *place == code).map(|(letter, _)| letter)
    };
    held(LOW, FIRST_LOW).or_else(|| held(HIGH, FIRST_HIGH)).or_else(|| among(&LATER_SYMBOLS, code))
}

fn among(known: &[Dingbat], code: u32) -> Option<char> {
    known.iter().find(|known| known.code == code).map(|known| known.shown)
}

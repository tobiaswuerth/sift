const ALPHABET: u32 = 26;
pub(crate) const FIGURE_BASE: u32 = 10;
const MOST_ALIKE_LETTERS: u32 = 30;
const LARGEST_ROMAN: u32 = 3999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NumberForm {
    Figures,
    Padded,
    RepeatedLetters,
    CountedLetters,
    Roman,
    Silent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NumberStyle {
    pub(crate) form: NumberForm,
    pub(crate) capital: bool,
}

struct RomanSign {
    value: u32,
    sign: &'static str,
}

const ROMAN_SIGNS: [RomanSign; 13] = [
    RomanSign { value: 1000, sign: "m" },
    RomanSign { value: 900, sign: "cm" },
    RomanSign { value: 500, sign: "d" },
    RomanSign { value: 400, sign: "cd" },
    RomanSign { value: 100, sign: "c" },
    RomanSign { value: 90, sign: "xc" },
    RomanSign { value: 50, sign: "l" },
    RomanSign { value: 40, sign: "xl" },
    RomanSign { value: 10, sign: "x" },
    RomanSign { value: 9, sign: "ix" },
    RomanSign { value: 5, sign: "v" },
    RomanSign { value: 4, sign: "iv" },
    RomanSign { value: 1, sign: "i" },
];

impl NumberStyle {
    pub(crate) const FIGURES: Self = Self::small(NumberForm::Figures);

    pub(crate) const fn small(form: NumberForm) -> Self {
        Self { form, capital: false }
    }

    pub(crate) const fn capital(form: NumberForm) -> Self {
        Self { form, capital: true }
    }

    pub(crate) fn written(self, number: u32) -> String {
        let signs = match self.form {
            NumberForm::Silent => return String::new(),
            NumberForm::Padded => return format!("{number:02}"),
            NumberForm::Figures => None,
            NumberForm::RepeatedLetters => repeated(number),
            NumberForm::CountedLetters => counted(number),
            NumberForm::Roman => roman(number),
        };
        let signs = signs.unwrap_or_else(|| number.to_string());
        if self.capital { signs.to_ascii_uppercase() } else { signs }
    }
}

pub(crate) fn whole(written: &str) -> Option<u32> {
    let digits = Some(written.trim()).filter(|written| !written.is_empty())?.chars();
    digits
        .map(|digit| digit.to_digit(FIGURE_BASE))
        .try_fold(0_u32, |value, digit| value.checked_mul(FIGURE_BASE)?.checked_add(digit?))
}

pub(crate) fn led(label: Option<String>, text: String) -> String {
    match label {
        Some(label) => format!("{label} {}", text.trim_start()),
        None => text,
    }
}

fn letter(place: u32) -> Option<char> {
    ('a'..='z').nth(sift_core::num::at(place))
}

fn repeated(number: u32) -> Option<String> {
    let place = number.checked_sub(1)?;
    let times = place.checked_div(ALPHABET)?.checked_add(1).filter(|times| *times <= MOST_ALIKE_LETTERS)?;
    let letter = letter(place.checked_rem(ALPHABET)?)?;
    Some((0..times).map(|_| letter).collect())
}

fn counted(number: u32) -> Option<String> {
    let mut letters = Vec::new();
    let mut rest = Some(number).filter(|number| *number > 0)?;
    while let Some(place) = rest.checked_sub(1) {
        letters.push(letter(place.checked_rem(ALPHABET)?)?);
        rest = place.checked_div(ALPHABET)?;
    }
    Some(letters.into_iter().rev().collect())
}

fn roman(number: u32) -> Option<String> {
    let mut rest = Some(number).filter(|number| (1..=LARGEST_ROMAN).contains(number))?;
    let mut signs = String::new();
    for RomanSign { value, sign } in &ROMAN_SIGNS {
        while let Some(less) = rest.checked_sub(*value) {
            signs.push_str(sign);
            rest = less;
        }
    }
    Some(signs)
}

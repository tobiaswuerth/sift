use std::borrow::Cow;
use std::ops::RangeInclusive;

struct Raising {
    plain: char,
    raised: char,
}

const RAISINGS: [Raising; 18] = [
    Raising { plain: '0', raised: '⁰' },
    Raising { plain: '1', raised: '¹' },
    Raising { plain: '2', raised: '²' },
    Raising { plain: '3', raised: '³' },
    Raising { plain: '4', raised: '⁴' },
    Raising { plain: '5', raised: '⁵' },
    Raising { plain: '6', raised: '⁶' },
    Raising { plain: '7', raised: '⁷' },
    Raising { plain: '8', raised: '⁸' },
    Raising { plain: '9', raised: '⁹' },
    Raising { plain: '+', raised: '⁺' },
    Raising { plain: '-', raised: '⁻' },
    Raising { plain: '\u{2212}', raised: '⁻' },
    Raising { plain: '=', raised: '⁼' },
    Raising { plain: '(', raised: '⁽' },
    Raising { plain: ')', raised: '⁾' },
    Raising { plain: 'n', raised: 'ⁿ' },
    Raising { plain: 'i', raised: 'ⁱ' },
];
const SUPERSCRIPT: &str = "superscript";
const LONGEST_UNIT: usize = 3;
const POWERS: RangeInclusive<char> = '2'..='4';
const PARTED_BY: [char; 2] = [',', ' '];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum RunHeight {
    #[default]
    Level,
    Raised,
}

impl RunHeight {
    pub(crate) fn of(aligned: Option<&str>) -> Self {
        if aligned == Some(SUPERSCRIPT) { Self::Raised } else { Self::Level }
    }

    pub(crate) fn written<'t>(self, before: &str, said: &'t str) -> Cow<'t, str> {
        match self {
            Self::Level => Cow::Borrowed(said),
            Self::Raised => raised(before, said),
        }
    }
}

fn raised<'t>(before: &str, said: &'t str) -> Cow<'t, str> {
    let joins = !before.is_empty() && !before.ends_with(char::is_whitespace);
    let counts = said.starts_with(|letter: char| letter.is_ascii_digit());
    if !joins || said.starts_with(char::is_whitespace) || (is_power(said) && ends_in_a_unit(before)) {
        return Cow::Borrowed(said);
    }
    if is_formula(said) {
        return Cow::Owned(said.chars().map(|letter| lifted(letter).unwrap_or(letter)).collect());
    }
    if !counts {
        return Cow::Borrowed(said);
    }
    let figure = |letter: char| Some(letter).filter(char::is_ascii_digit).and_then(lifted).unwrap_or(letter);
    Cow::Owned(said.chars().map(figure).collect())
}

fn is_power(said: &str) -> bool {
    let mut letters = said.chars();
    letters.next().is_some_and(|figure| POWERS.contains(&figure)) && !letters.next().is_some_and(char::is_alphanumeric)
}

fn ends_in_a_unit(before: &str) -> bool {
    let letters = before.chars().rev().take_while(|letter| letter.is_alphabetic() && !is_lifted(*letter));
    (1..=LONGEST_UNIT).contains(&letters.take(LONGEST_UNIT.saturating_add(1)).count())
}

fn is_lifted(letter: char) -> bool {
    RAISINGS.iter().any(|raising| raising.raised == letter)
}

fn is_formula(said: &str) -> bool {
    let known = said.chars().all(|letter| lifted(letter).is_some() || PARTED_BY.contains(&letter));
    let word = said.chars().zip(said.chars().skip(1)).any(|(one, next)| one.is_alphabetic() && next.is_alphabetic());
    known && !word
}

fn lifted(letter: char) -> Option<char> {
    RAISINGS.iter().find(|raising| raising.plain == letter).map(|raising| raising.raised)
}

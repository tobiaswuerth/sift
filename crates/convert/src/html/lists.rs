use sift_core::text::Kind;

use super::markup::Began;
use crate::numbers::{NumberForm, NumberStyle};

const ORDERED: &str = "ol";
const UNORDERED: [&str; 3] = ["ul", "menu", "dir"];
const MOST_OPEN_LISTS: usize = 1 << 8;
const WEB_ENTRY: &str = "li";
const UNNUMBERED: NumberStyle = NumberStyle::small(NumberForm::Silent);
const WEB_LETTERS: NumberForm = NumberForm::CountedLetters;

struct NamedStyle {
    name: &'static str,
    style: NumberStyle,
}

const NAMED_STYLES: [NamedStyle; 11] = [
    NamedStyle { name: "decimal", style: NumberStyle::FIGURES },
    NamedStyle { name: "none", style: UNNUMBERED },
    NamedStyle { name: "disc", style: UNNUMBERED },
    NamedStyle { name: "circle", style: UNNUMBERED },
    NamedStyle { name: "square", style: UNNUMBERED },
    NamedStyle { name: "lower-alpha", style: NumberStyle::small(WEB_LETTERS) },
    NamedStyle { name: "lower-latin", style: NumberStyle::small(WEB_LETTERS) },
    NamedStyle { name: "upper-alpha", style: NumberStyle::capital(WEB_LETTERS) },
    NamedStyle { name: "upper-latin", style: NumberStyle::capital(WEB_LETTERS) },
    NamedStyle { name: "lower-roman", style: NumberStyle::small(NumberForm::Roman) },
    NamedStyle { name: "upper-roman", style: NumberStyle::capital(NumberForm::Roman) },
];

struct WebList {
    ordered: bool,
    style: NumberStyle,
    next: i64,
    step: i64,
}

#[derive(Default)]
pub(super) struct ListNumbers {
    open: Vec<WebList>,
    owed: Option<String>,
}

impl ListNumbers {
    pub(super) fn enter(&mut self, element: &Began<'_>) {
        if element.name.eq_ignore_ascii_case(ORDERED) {
            self.open(ordered(element));
        } else if is_unordered(element.name) {
            self.open(WebList { ordered: false, style: UNNUMBERED, next: 1, step: 1 });
        } else if element.name.eq_ignore_ascii_case(WEB_ENTRY) {
            self.owed = self.open.last_mut().and_then(|list| list.number(element));
        }
    }

    fn open(&mut self, list: WebList) {
        if self.open.len() < MOST_OPEN_LISTS {
            self.open.push(list);
        }
    }

    pub(super) fn leave(&mut self, name: &str) {
        if name.eq_ignore_ascii_case(WEB_ENTRY) {
            self.owed = None;
        }
        let ordered = name.eq_ignore_ascii_case(ORDERED);
        if ordered || is_unordered(name) {
            self.owed = None;
            let last = self.open.iter().rposition(|list| list.ordered == ordered);
            self.open.truncate(last.unwrap_or(self.open.len()));
        }
    }

    pub(super) fn owed(&mut self, kind: Option<Kind>) -> Option<String> {
        self.owed.take().filter(|_| kind != Some(Kind::Code))
    }
}

impl WebList {
    fn number(&mut self, element: &Began<'_>) -> Option<String> {
        let number = figure(element, "value").unwrap_or(self.next);
        self.next = number.saturating_add(self.step);
        let style = declared_style(element).unwrap_or(self.style);
        if style == UNNUMBERED {
            return None;
        }
        let counted = u32::try_from(number).unwrap_or(u32::MAX);
        Some(if number < 0 { number.to_string() } else { style.written(counted) })
    }
}

fn ordered(element: &Began<'_>) -> WebList {
    let begins = figure(element, "start");
    let reversed = element.attribute("reversed").is_some();
    let typed = match element.attribute("type").unwrap_or_default().trim() {
        "a" => NumberStyle::small(WEB_LETTERS),
        "A" => NumberStyle::capital(WEB_LETTERS),
        "i" => NumberStyle::small(NumberForm::Roman),
        "I" => NumberStyle::capital(NumberForm::Roman),
        _ => NumberStyle::FIGURES,
    };
    let countless = reversed && begins.is_none();
    WebList {
        ordered: true,
        style: if countless { UNNUMBERED } else { declared_style(element).unwrap_or(typed) },
        next: begins.unwrap_or(1),
        step: if reversed { -1 } else { 1 },
    }
}

fn declared_style(element: &Began<'_>) -> Option<NumberStyle> {
    let declared = element.declared("list-style-type").or_else(|| element.declared("list-style"))?;
    let known = |word: &str| NAMED_STYLES.iter().find(|named| named.name.eq_ignore_ascii_case(word));
    declared.split_whitespace().find_map(known).map(|named| named.style)
}

fn is_unordered(name: &str) -> bool {
    UNORDERED.iter().any(|known| known.eq_ignore_ascii_case(name))
}

fn figure(element: &Began<'_>, name: &str) -> Option<i64> {
    let written = element.attribute(name)?.trim();
    written.parse::<i32>().map_or(None, |number| Some(i64::from(number)))
}

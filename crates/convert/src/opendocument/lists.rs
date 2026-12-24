use std::array;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::Read;
use std::mem;
use std::rc::Rc;

use sift_core::num::{at, thin};

use crate::counting::{CountedLevel, CountedLevels, LIST_LEVELS, LevelRule, ListCount, MOST_LEVEL_TEXT, MOST_LISTS};
use crate::fault::ConvertFault;
use crate::numbers::{NumberForm, NumberStyle, whole};
use crate::office::xml::{Events, Namespace, Tag};

const LIST_ELEMENT: &str = "list";
const ENTRY_ELEMENT: &str = "list-item";
const LIST_STYLE: &str = "list-style";
const OUTLINE_STYLE: &str = "outline-style";
const NUMBERED_LEVELS: [&str; 2] = ["list-level-style-number", "outline-level-style"];
const UNSHOWN_NUMBER: NumberStyle = NumberStyle::small(NumberForm::Silent);

#[derive(Default)]
struct OpenScheme {
    rules: [Option<LevelRule>; LIST_LEVELS],
}

#[derive(Default)]
struct OpenCounts {
    outline: ListCount,
    last: ListCount,
    named: BTreeMap<String, ListCount>,
}

#[derive(Default)]
pub(super) struct OpenNumbering {
    schemes: BTreeMap<String, OpenScheme>,
    outline: OpenScheme,
    counts: RefCell<OpenCounts>,
}

#[derive(Clone, Copy, Default)]
enum EntryNumber {
    #[default]
    Unnumbered,
    Next,
    Anew(u32),
}

pub(super) struct OpenLists<'s> {
    numbering: &'s OpenNumbering,
    count: ListCount,
    styles: Vec<Option<Rc<str>>>,
    entry: EntryNumber,
}

impl OpenNumbering {
    pub(super) fn is_scheme(element: &Tag) -> bool {
        element.space() == Namespace::OpenText && [LIST_STYLE, OUTLINE_STYLE].contains(&element.name())
    }

    pub(super) fn read<R: Read>(&mut self, events: &mut Events<R>, element: &Tag) -> Result<(), ConvertFault> {
        let scheme = read_scheme(events)?;
        if element.name() == OUTLINE_STYLE {
            self.outline = scheme;
        } else if self.schemes.len() < MOST_LISTS {
            let name = element.attribute(Namespace::OpenStyle, "name").unwrap_or_default();
            self.schemes.insert(name.to_owned(), scheme);
        }
        Ok(())
    }

    fn headed(&self, heading: &Tag) -> Option<String> {
        if heading.flagged(Namespace::OpenText, "is-list-header") {
            return None;
        }
        let level = figure(heading, "outline-level").unwrap_or(1).checked_sub(1)?;
        let levels = self.outline.levels();
        let usual = levels.get(at(level)).copied().flatten().map(|counted| counted.start);
        let begins = figure(heading, "start-value").or(usual);
        let anew = begins.filter(|_| heading.flagged(Namespace::OpenText, "restart-numbering"));
        self.counts.borrow_mut().outline.next(&levels, level, anew)
    }

    fn begun(&self, list: &Tag) -> ListCount {
        let counts = self.counts.borrow();
        match list.attribute(Namespace::OpenText, "continue-list") {
            Some(name) => counts.named.get(name).copied().unwrap_or_default(),
            None if list.flagged(Namespace::OpenText, "continue-numbering") => counts.last,
            None => ListCount::default(),
        }
    }

    fn close(&self, list: &Tag, count: ListCount) {
        let mut counts = self.counts.borrow_mut();
        counts.last = count;
        if let Some(name) = list.attribute(Namespace::Other, "id").filter(|_| counts.named.len() < MOST_LISTS) {
            counts.named.insert(name.to_owned(), count);
        }
    }
}

impl OpenScheme {
    fn levels(&self) -> CountedLevels<'_> {
        self.rules.each_ref().map(|rule| rule.as_ref().map(|rule| CountedLevel { rule, start: rule.start }))
    }
}

impl<'s> OpenLists<'s> {
    pub(super) const fn new(numbering: &'s OpenNumbering) -> Self {
        Self { numbering, count: ListCount::NONE, styles: Vec::new(), entry: EntryNumber::Unnumbered }
    }

    pub(super) const fn is_open(&self) -> bool {
        !self.styles.is_empty()
    }

    pub(super) fn enter(&mut self, element: &Tag) {
        if element.is(Namespace::OpenText, LIST_ELEMENT) {
            if !self.is_open() {
                self.count = self.numbering.begun(element);
            }
            let own = element.attribute(Namespace::OpenText, "style-name").map(Rc::from);
            self.styles.push(own.or_else(|| self.styles.last().cloned().flatten()));
            self.entry = EntryNumber::Unnumbered;
        } else if element.is(Namespace::OpenText, ENTRY_ELEMENT) {
            self.entry = figure(element, "start-value").map_or(EntryNumber::Next, EntryNumber::Anew);
        }
    }

    pub(super) fn leave(&mut self, element: &Tag) {
        if element.is(Namespace::OpenText, LIST_ELEMENT) {
            self.styles.pop();
            self.entry = EntryNumber::Unnumbered;
            self.numbering.close(element, self.count);
        }
    }

    pub(super) fn label(&mut self, element: &Tag) -> Option<String> {
        let entry = mem::take(&mut self.entry);
        let scheme = self.styles.last().and_then(|style| self.numbering.schemes.get(style.as_deref()?));
        let Some(scheme) = scheme else {
            return if element.name() == "h" { self.numbering.headed(element) } else { None };
        };
        let anew = match entry {
            EntryNumber::Unnumbered => return None,
            EntryNumber::Next => None,
            EntryNumber::Anew(number) => Some(number),
        };
        self.count.next(&scheme.levels(), thin(self.styles.len()).saturating_sub(1), anew)
    }
}

struct OpenLevel {
    style: Option<NumberStyle>,
    start: u32,
    prefix: String,
    suffix: String,
    shown: usize,
}

fn read_scheme<R: Read>(events: &mut Events<R>) -> Result<OpenScheme, ConvertFault> {
    let mut levels: [Option<OpenLevel>; LIST_LEVELS] = array::from_fn(|_| None);
    while let Some(child) = events.child()? {
        let place = figure(&child, "level").and_then(|level| levels.get_mut(at(level.checked_sub(1)?)));
        if let Some(place) = place.filter(|_| child.space() == Namespace::OpenText) {
            *place = Some(open_level(&child));
        }
        events.skip()?;
    }
    let rules = array::from_fn(|of| {
        let level = levels.get(of)?.as_ref()?;
        let text = pattern(&levels, of, level);
        Some(LevelRule { start: level.start, style: level.style, text, legal: false, restart: None })
    });
    Ok(OpenScheme { rules })
}

fn open_level(element: &Tag) -> OpenLevel {
    let affix = |name: &str| {
        let written = element.attribute(Namespace::OpenStyle, name).unwrap_or_default();
        Some(written).filter(|written| written.len() <= MOST_LEVEL_TEXT).unwrap_or_default().to_owned()
    };
    OpenLevel {
        style: NUMBERED_LEVELS.contains(&element.name()).then(|| styled(element)),
        start: figure(element, "start-value").unwrap_or(1),
        prefix: affix("num-prefix"),
        suffix: affix("num-suffix"),
        shown: at(figure(element, "display-levels").unwrap_or(1)),
    }
}

fn pattern(levels: &[Option<OpenLevel>], of: usize, level: &OpenLevel) -> String {
    let shown = if level.style == Some(UNSHOWN_NUMBER) { 0 } else { level.shown.max(1) };
    let numbered = |other: &Option<OpenLevel>| {
        other.as_ref().and_then(|other| other.style).is_some_and(|style| style != UNSHOWN_NUMBER)
    };
    let upper = of.saturating_add(1);
    let places = levels.iter().zip(1..=LIST_LEVELS).take(upper).skip(upper.saturating_sub(shown));
    let numbers = places.filter(|(other, _)| numbered(other)).map(|(_, place)| format!("%{place}"));
    let numbers: Vec<String> = numbers.collect();
    format!("{}{}{}", level.prefix, numbers.join("."), level.suffix)
}

fn styled(element: &Tag) -> NumberStyle {
    let synced = element.flagged(Namespace::OpenStyle, "num-letter-sync");
    let letters = if synced { NumberForm::RepeatedLetters } else { NumberForm::CountedLetters };
    match element.attribute(Namespace::OpenStyle, "num-format").unwrap_or_default() {
        "" => UNSHOWN_NUMBER,
        "a" => NumberStyle::small(letters),
        "A" => NumberStyle::capital(letters),
        "i" => NumberStyle::small(NumberForm::Roman),
        "I" => NumberStyle::capital(NumberForm::Roman),
        _ => NumberStyle::FIGURES,
    }
}

fn figure(element: &Tag, name: &str) -> Option<u32> {
    whole(element.attribute(Namespace::OpenText, name)?)
}

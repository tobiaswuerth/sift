use std::ops::Range;

use sift_core::num::{at, thin};

const TRACKED: [&str; 48] = [
    "table",
    "td",
    "th",
    "tr",
    "tbody",
    "thead",
    "tfoot",
    "li",
    "dt",
    "dd",
    "ul",
    "ol",
    "menu",
    "dl",
    "p",
    "div",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "pre",
    "section",
    "article",
    "header",
    "footer",
    "main",
    "aside",
    "nav",
    "blockquote",
    "figure",
    "figcaption",
    "form",
    "fieldset",
    "address",
    "center",
    "details",
    "summary",
    "dialog",
    "hgroup",
    "dir",
    "search",
    "hr",
    "body",
    "caption",
    "legend",
    "button",
];
const TABLE: Range<usize> = 0..1;
const CELLS: Range<usize> = 1..3;
const CELLS_AND_ROWS: Range<usize> = 1..4;
const TABLE_GROUPS: Range<usize> = 4..7;
const LIST_ENTRY: Range<usize> = 7..8;
const TERMS: Range<usize> = 8..10;
const LISTS: Range<usize> = 10..13;
const DEFINITIONS: Range<usize> = 13..14;
const PARAGRAPHS: Range<usize> = 14..15;
const ENDS_A_PARAGRAPH: Range<usize> = 0..44;
const OWN: usize = TRACKED.len();
const SEALED: [&str; 4] = ["script", "style", "template", "noscript"];

struct ImpliedEnd {
    begun: Range<usize>,
    ends: Range<usize>,
    within: &'static [Range<usize>],
}

const IMPLIED: [ImpliedEnd; 6] = [
    ImpliedEnd { begun: CELLS, ends: CELLS, within: &[TABLE] },
    ImpliedEnd { begun: 3..4, ends: CELLS_AND_ROWS, within: &[TABLE] },
    ImpliedEnd { begun: TABLE_GROUPS, ends: TABLE_GROUPS, within: &[TABLE] },
    ImpliedEnd { begun: LIST_ENTRY, ends: LIST_ENTRY, within: &[LISTS, TABLE] },
    ImpliedEnd { begun: TERMS, ends: TERMS, within: &[DEFINITIONS, TABLE] },
    ImpliedEnd { begun: ENDS_A_PARAGRAPH, ends: PARAGRAPHS, within: &[TABLE] },
];

struct HiddenPart {
    name: String,
    from: usize,
    sealed: bool,
}

pub(super) struct OpenElements {
    open: Vec<u8>,
    places: Vec<Vec<u32>>,
    hidden: Option<HiddenPart>,
}

impl Default for OpenElements {
    fn default() -> Self {
        Self { open: Vec::new(), places: vec![Vec::new(); OWN.saturating_add(1)], hidden: None }
    }
}

impl OpenElements {
    pub(super) const fn hides(&self) -> bool {
        self.hidden.is_some()
    }

    pub(super) fn hide(&mut self, name: &str) {
        let sealed = among(&SEALED, name);
        self.hidden = Some(HiddenPart { name: name.to_owned(), from: self.open.len(), sealed });
        self.push(name);
    }

    pub(super) fn make_way_for(&mut self, name: &str) {
        let Some(begun) = self.tag(name) else { return };
        for rule in IMPLIED.iter().filter(|rule| rule.begun.contains(&begun)) {
            let floor = self.last(rule.within);
            let above = rule.ends.clone().filter_map(|tag| self.place(tag)).filter(|place| Some(*place) > floor);
            if let Some(place) = above.min() {
                self.end_from(place);
            }
        }
    }

    pub(super) fn push(&mut self, name: &str) {
        let Some(tag) = self.tag(name) else { return };
        let Some(places) = self.places.get_mut(tag) else { return };
        places.push(thin(self.open.len()));
        self.open.push(u8::try_from(tag).unwrap_or(u8::MAX));
    }

    pub(super) fn close(&mut self, name: &str) -> bool {
        let from = self.hidden.as_ref().map(|hidden| hidden.from);
        let ended = self.tag(name).and_then(|tag| {
            let floor = self.last(scope(tag));
            self.place(tag).filter(|place| Some(*place) > floor)
        });
        if let Some(place) = ended {
            self.end_from(place);
        }
        from.is_none_or(|from| !self.hides() && ended != Some(from))
    }

    fn tag(&self, name: &str) -> Option<usize> {
        let hidden = self.hidden.as_ref();
        let own = hidden.filter(|hidden| hidden.name.eq_ignore_ascii_case(name)).map(|_| OWN);
        if hidden.is_some_and(|hidden| hidden.sealed) {
            return own;
        }
        TRACKED.iter().position(|tracked| tracked.eq_ignore_ascii_case(name)).or(own)
    }

    fn place(&self, tag: usize) -> Option<usize> {
        self.places.get(tag)?.last().map(|place| at(*place))
    }

    fn last(&self, groups: &[Range<usize>]) -> Option<usize> {
        groups.iter().cloned().flatten().filter_map(|tag| self.place(tag)).max()
    }

    fn end_from(&mut self, place: usize) {
        for tag in self.open.drain(place..) {
            self.places.get_mut(usize::from(tag)).map(Vec::pop);
        }
        self.hidden = self.hidden.take().filter(|hidden| hidden.from < place);
    }
}

fn scope(tag: usize) -> &'static [Range<usize>] {
    if TABLE.contains(&tag) {
        &[]
    } else if LIST_ENTRY.contains(&tag) {
        &[LISTS, TABLE]
    } else {
        &[TABLE]
    }
}

fn among(names: &[&str], name: &str) -> bool {
    names.iter().any(|known| known.eq_ignore_ascii_case(name))
}

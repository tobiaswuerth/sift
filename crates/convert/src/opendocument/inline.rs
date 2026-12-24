use std::io::Read;

use sift_core::num::far;
use sift_core::text::Kind;

use super::held::HeldText;
use super::label::{OpenAside, OpenLabel, OpenSaid};
use super::styles::{OpenStyles, StyleFamily};
use crate::fault::ConvertFault;
use crate::office::xml::{Event, Events, Namespace, Tag};
use crate::raised::RunHeight;

const MOST_SPACES: usize = 1 << 10;
const OPEN_UNSHOWN: &[&str] =
    &["note-citation", "ruby-text", "tracked-changes", "hidden-paragraph", "page-number", "page-count", "script"];
const OPEN_HOLDERS: &[&str] = &[
    "document",
    "document-content",
    "body",
    "text",
    "spreadsheet",
    "presentation",
    "drawing",
    "chart",
    "image",
    "forms",
];
const ASIDE_COST: usize = 48;

#[derive(Default)]
pub(super) struct Inline {
    pub(super) text: String,
    pub(super) asides: Vec<OpenAside>,
    pub(super) veiled: bool,
    pub(super) numbered: bool,
    height: RunHeight,
}

impl Inline {
    pub(super) fn paragraph<R: Read>(
        events: &mut Events<R>,
        styles: &OpenStyles,
        held: &HeldText,
    ) -> Result<Self, ConvertFault> {
        let mut inline = Self::default();
        inline.read(events, styles, held)?;
        if inline.veiled {
            held.release(inline.weight());
            return Ok(Self { veiled: true, ..Self::default() });
        }
        Ok(inline)
    }

    pub(super) fn weight(&self) -> usize {
        let beside =
            |total: usize, aside: &OpenAside| total.saturating_add(aside.text.len()).saturating_add(ASIDE_COST);
        self.asides.iter().fold(self.text.len(), beside)
    }

    fn read<R: Read>(
        &mut self,
        events: &mut Events<R>,
        styles: &OpenStyles,
        held: &HeldText,
    ) -> Result<(), ConvertFault> {
        let first = self.asides.len();
        let mut label = OpenLabel::default();
        loop {
            match events.next()? {
                Event::End => return self.describe(first, label.asides(), held),
                Event::Text(text) => self.write(&text, held)?,
                Event::Start(element) if OpenLabel::named(&element) => label.read(events, &element)?,
                Event::Start(element) => {
                    label.notice(&element);
                    self.enter(events, styles, held, &element)?;
                }
            }
        }
    }

    fn write(&mut self, text: &str, held: &HeldText) -> Result<(), ConvertFault> {
        let text = self.height.written(&self.text, text);
        held.take(text.len())?;
        self.text.push_str(&text);
        Ok(())
    }

    fn describe(&mut self, first: usize, told: Vec<OpenAside>, held: &HeldText) -> Result<(), ConvertFault> {
        told.iter().try_for_each(|aside| held.take(aside.text.len().saturating_add(ASIDE_COST)))?;
        self.asides.splice(first..first, told);
        Ok(())
    }

    fn number(&mut self, told: &str, held: &HeldText) -> Result<(), ConvertFault> {
        let told = told.trim();
        if told.is_empty() {
            return Ok(());
        }
        self.numbered = true;
        self.write(told, held)?;
        self.write(" ", held)
    }

    fn enter<R: Read>(
        &mut self,
        events: &mut Events<R>,
        styles: &OpenStyles,
        held: &HeldText,
        element: &Tag,
    ) -> Result<(), ConvertFault> {
        if passed_over(element, styles) {
            self.veiled = self.veiled || element.is(Namespace::OpenText, "hidden-paragraph") && concealed(element);
            return events.skip();
        }
        if element.is(Namespace::OpenText, "number") {
            return self.number(&events.text()?, held);
        }
        if let Some(sign) = sign(element) {
            self.write(&sign, held)?;
            return events.skip();
        }
        if !paragraph(element) {
            let outer = self.height;
            self.height = if styles.raises(element) { RunHeight::Raised } else { outer };
            self.read(events, styles, held)?;
            self.height = outer;
            return Ok(());
        }
        held.take(ASIDE_COST)?;
        let mut aside = Self::paragraph(events, styles, held)?;
        self.asides.push(OpenAside { said: OpenSaid::Words(Kind::Paragraph), text: aside.text });
        self.asides.append(&mut aside.asides);
        Ok(())
    }
}

pub(super) fn paragraph(element: &Tag) -> bool {
    element.is(Namespace::OpenText, "p") || element.is(Namespace::OpenText, "h")
}

pub(super) fn passed_over(element: &Tag, styles: &OpenStyles) -> bool {
    let unshown = element.space() == Namespace::OpenText && OPEN_UNSHOWN.contains(&element.name());
    let veiled = styles.hides(StyleFamily::Span, element) || styles.hides(StyleFamily::Paragraph, element);
    let drawn = element.space() == Namespace::OpenPicture || element.is(Namespace::OpenDrawing, "image-map");
    let wordless = element.space() == Namespace::OpenOffice && !OPEN_HOLDERS.contains(&element.name());
    unshown || veiled || concealed(element) || drawn || wordless
}

fn concealed(element: &Tag) -> bool {
    element.attribute(Namespace::OpenText, "display") == Some("none")
        || element.flagged(Namespace::OpenText, "is-hidden")
}

fn sign(element: &Tag) -> Option<String> {
    if element.space() != Namespace::OpenText {
        return None;
    }
    match element.name() {
        "tab" => Some("\t".to_owned()),
        "line-break" => Some("\n".to_owned()),
        "s" => Some(" ".repeat(far(u64::from(counted(element, Namespace::OpenText, "c"))).min(MOST_SPACES))),
        _ => None,
    }
}

fn counted(element: &Tag, space: Namespace, name: &str) -> u32 {
    element.attribute(space, name).map_or(Ok(1), |times| times.trim().parse::<u32>()).unwrap_or(1)
}

pub(super) fn repeated(element: &Tag, space: Namespace, name: &str) -> u32 {
    counted(element, space, name).max(1)
}

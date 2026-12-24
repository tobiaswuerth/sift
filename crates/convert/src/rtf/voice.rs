use std::collections::BTreeMap;
use std::mem;

use super::draft::{RtfAside, RtfDraft, RtfEnding, RtfShape};
use super::words::RtfDestination;
use crate::fault::ConvertFault;
use crate::symbols::of_field;

const MOST_INSTRUCTION: usize = 1 << 10;
const RTF_HEADING: &str = "heading ";
const RTF_LEVEL_RADIX: u32 = 10;
const RTF_DESCRIPTION: &str = "wzDescription";

#[derive(Clone, Copy)]
pub(super) struct RtfGroup {
    pub(super) destination: RtfDestination,
    pub(super) hidden: bool,
    pub(super) quiet: bool,
    pub(super) font: Option<i32>,
    pub(super) skips: usize,
    pub(super) style: Option<i32>,
}

impl RtfGroup {
    pub(super) fn silent(&self) -> bool {
        let wordless = [RtfDestination::Skipped, RtfDestination::Picture, RtfDestination::Property];
        let hideable = [RtfDestination::Shown, RtfDestination::Note, RtfDestination::Instruction];
        wordless.contains(&self.destination) || (self.hidden && hideable.contains(&self.destination))
    }
}

#[derive(Default)]
struct RtfProperty {
    name: String,
    value: String,
}

impl RtfProperty {
    fn describes(&self) -> bool {
        self.name.trim() == RTF_DESCRIPTION
    }
}

#[derive(Default)]
struct RtfField {
    instruction: String,
    owed: Option<char>,
}

impl RtfField {
    fn instruct(&mut self, text: &str) {
        if self.instruction.len() < MOST_INSTRUCTION {
            self.instruction.push_str(text);
        }
    }

    fn close(&mut self) {
        self.owed = of_field(&mem::take(&mut self.instruction));
    }
}

#[derive(Default)]
struct RtfStyles {
    named: String,
    levels: BTreeMap<i32, u8>,
}

impl RtfStyles {
    fn close(&mut self, style: Option<i32>) {
        let name = mem::take(&mut self.named).to_ascii_lowercase();
        let Some(style) = style else { return };
        let written = name.trim().strip_prefix(RTF_HEADING).map(|rest| rest.trim_end_matches(';').trim());
        let figure = written.filter(|written| written.len() == 1).and_then(|written| written.chars().next());
        let level =
            figure.and_then(|figure| figure.to_digit(RTF_LEVEL_RADIX)).map(|level| u8::try_from(level).unwrap_or(1));
        if let Some(level) = level {
            self.levels.insert(style, level);
        }
    }
}

#[derive(Default)]
pub(super) struct RtfVoice {
    pub(super) draft: RtfDraft,
    pub(super) web: Option<String>,
    note: String,
    property: RtfProperty,
    styles: RtfStyles,
    field: RtfField,
    begun: bool,
}

impl RtfVoice {
    pub(super) fn say(&mut self, group: &RtfGroup, text: &str) {
        if group.silent() {
            return;
        }
        match group.destination {
            RtfDestination::Styles => self.styles.named.push_str(text),
            RtfDestination::Instruction => self.field.instruct(text),
            RtfDestination::PropertyName => self.property.name.push_str(text),
            RtfDestination::PropertyValue if self.property.describes() => self.property.value.push_str(text),
            RtfDestination::PropertyValue
            | RtfDestination::Skipped
            | RtfDestination::Fonts
            | RtfDestination::Picture
            | RtfDestination::Property => {}
            RtfDestination::Note => {
                self.begin(text);
                self.note.push_str(text);
            }
            RtfDestination::Markup => self.web.iter_mut().for_each(|web| web.push_str(text)),
            RtfDestination::Shown => self.show(group, text),
        }
    }

    fn begin(&mut self, text: &str) {
        if !text.trim().is_empty() {
            self.begun = true;
            self.field.owed = None;
        }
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

    pub(super) fn wrap(&mut self, group: &RtfGroup) {
        if group.destination == RtfDestination::Shown && !self.begun && self.web.is_none() {
            self.web = Some(String::new());
        }
    }

    pub(super) fn heeds(&self, group: &RtfGroup) -> bool {
        match group.destination {
            RtfDestination::Note => self.web.is_none(),
            RtfDestination::Markup => self.web.is_some(),
            RtfDestination::Shown => self.web.is_none() || !group.quiet,
            RtfDestination::PropertyValue => self.web.is_none() && self.property.describes(),
            RtfDestination::Skipped
            | RtfDestination::Fonts
            | RtfDestination::Styles
            | RtfDestination::Instruction
            | RtfDestination::Picture
            | RtfDestination::Property
            | RtfDestination::PropertyName => false,
        }
    }

    pub(super) fn end(&mut self, group: &RtfGroup, ending: RtfEnding) -> Result<(), ConvertFault> {
        match (group.destination, self.web.is_some()) {
            (RtfDestination::Note, _) => self.note.push('\n'),
            (RtfDestination::Shown | RtfDestination::Markup, true) => self.say(group, "\r\n"),
            (RtfDestination::Shown, false) => self.draft.end(ending)?,
            (RtfDestination::Markup, false)
            | (
                RtfDestination::Skipped
                | RtfDestination::Fonts
                | RtfDestination::Styles
                | RtfDestination::Instruction
                | RtfDestination::Picture
                | RtfDestination::Property
                | RtfDestination::PropertyName
                | RtfDestination::PropertyValue,
                _,
            ) => {}
        }
        Ok(())
    }

    pub(super) fn shape(&mut self, group: &RtfGroup, shape: RtfShape) {
        if group.destination == RtfDestination::Shown {
            self.draft.shape(shape);
        }
    }

    pub(super) fn shut(&mut self, closed: &RtfGroup, outer: &RtfGroup) {
        if closed.destination.is_shown()
            && let Some(sign) = self.field.owed.take().filter(|_| self.web.is_none())
        {
            self.say(closed, sign.encode_utf8(&mut [0; 4]));
        }
        if closed.destination == RtfDestination::Instruction && outer.destination != RtfDestination::Instruction {
            self.field.close();
        }
        if closed.destination == RtfDestination::Styles {
            self.styles.close(closed.style);
        }
        if closed.destination == RtfDestination::Note && outer.destination != RtfDestination::Note {
            self.draft.attach(RtfAside::Note, mem::take(&mut self.note));
        }
        if closed.destination == RtfDestination::Property && outer.destination != RtfDestination::Property {
            self.describe(outer);
        }
    }

    fn describe(&mut self, outer: &RtfGroup) {
        let property = mem::take(&mut self.property);
        let described = property.value.trim();
        if !described.is_empty() && !outer.hidden {
            self.begin(described);
            self.draft.attach(RtfAside::Picture, described.to_owned());
        }
    }

    pub(super) fn level(&self, style: i32) -> Option<u8> {
        self.styles.levels.get(&style).copied()
    }
}

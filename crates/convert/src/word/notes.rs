use std::collections::BTreeMap;

use crate::fault::ConvertFault;
use crate::office::package::{OfficeFile, Relations};
use crate::office::xml::Namespace;

use super::body::collected;
use super::items::{Item, NoteKind, NoteMark};
use super::story::{Rules, Story};
use super::styles::ParagraphStyles;

const UNSHOWN_NOTES: [&str; 3] = ["separator", "continuationSeparator", "continuationNotice"];
const MOST_NOTES: usize = 1 << 16;

pub(super) struct Notes {
    footnotes: BTreeMap<String, Vec<Item>>,
    endnotes: BTreeMap<String, Vec<Item>>,
}

impl Notes {
    pub(super) fn read(
        package: &mut OfficeFile<'_>,
        relations: &Relations,
        styles: &ParagraphStyles,
    ) -> Result<Self, ConvertFault> {
        let footnotes = read_notes(package, relations, styles, NoteKind::Foot)?;
        Ok(Self { footnotes, endnotes: read_notes(package, relations, styles, NoteKind::End)? })
    }

    pub(super) fn items(&self, mark: &NoteMark) -> &[Item] {
        let notes = match mark.kind {
            NoteKind::Foot => &self.footnotes,
            NoteKind::End => &self.endnotes,
        };
        notes.get(&mark.id).map_or(&[], Vec::as_slice)
    }
}

fn read_notes(
    package: &mut OfficeFile<'_>,
    relations: &Relations,
    styles: &ParagraphStyles,
    kind: NoteKind,
) -> Result<BTreeMap<String, Vec<Item>>, ConvertFault> {
    let mut notes = BTreeMap::new();
    let Some(path) = relations.parts(kind.part()).next() else { return Ok(notes) };
    let own = package.relations(path)?;
    let rules = Rules { styles, relations: &own, story: Story::Aside };
    let Some(mut events) = package.find(path)? else { return Ok(notes) };
    events.root()?;
    while let Some(child) = events.child()? {
        let shown = child.attribute(Namespace::Word, "type").is_none_or(|written| !UNSHOWN_NOTES.contains(&written));
        let Some(id) =
            child.attribute(Namespace::Word, "id").filter(|_| shown && child.is(Namespace::Word, kind.element()))
        else {
            events.skip()?;
            continue;
        };
        if notes.len() >= MOST_NOTES {
            return Err(ConvertFault::Refused("the file holds more notes than the converter reads".to_owned()));
        }
        if notes.insert(id.to_owned(), collected(&mut events, rules)?).is_some() {
            return Err(ConvertFault::Refused(format!("the file names the note `{id}` twice")));
        }
    }
    Ok(notes)
}
